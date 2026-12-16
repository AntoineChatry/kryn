//! Limit of answers generated at the same time by each provider (docs/DESIGN.md, step 3.3).
//!
//! A session takes a slot for one answer, not for its whole turn: while its tools run or
//! wait for the user, another session may use the server. First come, first served.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

struct Lane {
    active: u32,
    limit: u32,
    /// Incremented when the provider changes: turns started before must not go on with it.
    version: u64,
    /// Tickets waiting, the next one first.
    queue: VecDeque<u64>,
}

#[derive(Default)]
struct Lanes {
    by_provider: HashMap<i64, Lane>,
    last_ticket: u64,
}

impl Lanes {
    fn lane(&mut self, provider: i64) -> &mut Lane {
        self.by_provider.entry(provider).or_insert(Lane { active: 0, limit: 1, version: 0, queue: VecDeque::new() })
    }
}

#[derive(Default)]
pub struct Slots {
    lanes: Mutex<Lanes>,
    /// Something changed: those who wait look again.
    changed: Notify,
}

/// The right to generate one answer, given back when dropped.
pub struct Slot<'a> {
    slots: &'a Slots,
    provider: i64,
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.slots.lanes().lane(self.provider).active -= 1;
        self.slots.changed.notify_waiters();
    }
}

/// Why no slot was given.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Cancelled,
    /// The provider was turned off, deleted or moved since the turn started.
    ProviderChanged,
}

/// A place in the queue, left when dropped.
struct Ticket<'a> {
    slots: &'a Slots,
    provider: i64,
    number: u64,
}

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        self.slots.lanes().lane(self.provider).queue.retain(|n| *n != self.number);
        self.slots.changed.notify_waiters();
    }
}

impl Slots {
    /// Nothing can fail while the lock is held: the state stays right even if poisoned.
    fn lanes(&self) -> MutexGuard<'_, Lanes> {
        self.lanes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Applies at once, also to those who already wait. Answers in progress go on.
    pub fn set_limit(&self, provider: i64, limit: u32) {
        self.lanes().lane(provider).limit = limit.max(1);
        self.changed.notify_waiters();
    }

    /// To call once the change is stored: turns started before get no slot any more.
    pub fn provider_changed(&self, provider: i64) {
        self.lanes().lane(provider).version += 1;
        self.changed.notify_waiters();
    }

    /// To take when a turn starts, for `acquire`.
    pub fn version(&self, provider: i64) -> u64 {
        self.lanes().lane(provider).version
    }

    /// Waits for a slot. `waiting` is called once, only if it has to wait.
    pub async fn acquire(
        &self,
        provider: i64,
        version: u64,
        cancel: &CancellationToken,
        waiting: impl FnOnce(),
    ) -> Result<Slot<'_>, Refused> {
        let number = {
            let mut lanes = self.lanes();
            lanes.last_ticket += 1;
            let number = lanes.last_ticket;
            lanes.lane(provider).queue.push_back(number);
            number
        };
        let _ticket = Ticket { slots: self, provider, number };
        let mut waiting = Some(waiting);
        loop {
            // Registered before looking: a change in between is not missed.
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let mut lanes = self.lanes();
                let lane = lanes.lane(provider);
                if lane.version != version {
                    return Err(Refused::ProviderChanged);
                }
                if lane.active < lane.limit && lane.queue.front() == Some(&number) {
                    lane.active += 1;
                    return Ok(Slot { slots: self, provider });
                }
            }
            if cancel.is_cancelled() {
                return Err(Refused::Cancelled);
            }
            if let Some(f) = waiting.take() {
                f();
            }
            tokio::select! {
                _ = cancel.cancelled() => return Err(Refused::Cancelled),
                _ = changed => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    const SOON: Duration = Duration::from_secs(5);
    const A_MOMENT: Duration = Duration::from_millis(50);

    async fn take(s: &Slots, provider: i64) -> Slot<'_> {
        let cancel = CancellationToken::new();
        tokio::time::timeout(SOON, s.acquire(provider, 0, &cancel, || {})).await.expect("no slot").ok().unwrap()
    }

    async fn is_full(s: &Slots, provider: i64) -> bool {
        let cancel = CancellationToken::new();
        tokio::time::timeout(A_MOMENT, s.acquire(provider, 0, &cancel, || {})).await.is_err()
    }

    #[tokio::test]
    async fn one_at_a_time_until_told_otherwise_and_per_provider() {
        let s = Slots::default();
        let first = take(&s, 1).await;
        assert!(is_full(&s, 1).await);
        let _other_provider = take(&s, 2).await;
        drop(first);
        let _second = take(&s, 1).await;
        s.set_limit(1, 2);
        let _third = take(&s, 1).await;
        assert!(is_full(&s, 1).await);
    }

    #[tokio::test]
    async fn the_limit_holds_and_the_order_is_kept() {
        let s = Arc::new(Slots::default());
        s.set_limit(1, 2);
        let (active, peak) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
        let order = Arc::new(Mutex::new(vec![]));
        let mut tasks = vec![];
        for i in 0..8 {
            let (s, active, peak, order) = (s.clone(), active.clone(), peak.clone(), order.clone());
            tasks.push(tokio::spawn(async move {
                let cancel = CancellationToken::new();
                let _slot = s.acquire(1, 0, &cancel, || {}).await.ok().unwrap();
                order.lock().unwrap().push(i);
                peak.fetch_max(active.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(5)).await;
                active.fetch_sub(1, Ordering::SeqCst);
            }));
            // Each one is in the queue before the next.
            tokio::task::yield_now().await;
        }
        for t in tasks {
            tokio::time::timeout(SOON, t).await.expect("stuck").unwrap();
        }
        assert_eq!(peak.load(Ordering::SeqCst), 2);
        assert_eq!(*order.lock().unwrap(), (0..8).collect::<Vec<_>>());
    }

    #[tokio::test]
    async fn raising_the_limit_wakes_those_who_wait() {
        let s = Slots::default();
        let _first = take(&s, 1).await;
        let raise = async {
            tokio::time::sleep(A_MOMENT).await;
            s.set_limit(1, 2);
        };
        let (_second, ()) = tokio::join!(take(&s, 1), raise);
    }

    #[tokio::test]
    async fn cancelling_leaves_the_queue_without_blocking_the_next() {
        let s = Slots::default();
        let first = take(&s, 1).await;
        let cancel = CancellationToken::new();
        let told = AtomicU32::new(0);
        let waiting = s.acquire(1, 0, &cancel, || {
            told.fetch_add(1, Ordering::SeqCst);
        });
        let stop = async {
            tokio::time::sleep(A_MOMENT).await;
            cancel.cancel();
        };
        let (none, ()) = tokio::time::timeout(SOON, async { tokio::join!(waiting, stop) }).await.unwrap();
        assert_eq!(none.err(), Some(Refused::Cancelled));
        assert_eq!(told.load(Ordering::SeqCst), 1);
        assert!(s.lanes().lane(1).queue.is_empty());
        drop(first);
        let _next = take(&s, 1).await;
    }

    #[tokio::test]
    async fn a_changed_provider_refuses_the_turns_started_before() {
        let s = Slots::default();
        let first = take(&s, 1).await;
        let cancel = CancellationToken::new();
        let change = async {
            tokio::time::sleep(A_MOMENT).await;
            s.provider_changed(1);
        };
        let waiting = s.acquire(1, 0, &cancel, || {});
        let (refused, ()) = tokio::time::timeout(SOON, async { tokio::join!(waiting, change) }).await.unwrap();
        assert_eq!(refused.err(), Some(Refused::ProviderChanged));
        drop(first);
        assert!(s.acquire(1, 0, &cancel, || {}).await.is_err());
        assert!(s.acquire(1, s.version(1), &cancel, || {}).await.is_ok());
    }

    #[tokio::test]
    async fn a_cancelled_session_does_not_wait() {
        let s = Slots::default();
        let first = take(&s, 1).await;
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert!(s.acquire(1, 0, &cancel, || panic!("nothing to wait for")).await.is_err());
        drop(first);
        let _free = take(&s, 1).await;
    }
}
