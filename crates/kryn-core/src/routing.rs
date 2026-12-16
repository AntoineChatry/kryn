//! Model proposed for each type of task: the role of the agent that does it.
//!
//! Only used when a session or a plan is created, for an agent without a model of its own.
//! A session never changes its model by itself.

use serde::Serialize;

use crate::agents::{Agent, Role};
use crate::error::{CoreError, Result};
use crate::providers;
use crate::storage::Db;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Route {
    pub role: Role,
    pub provider_id: i64,
    pub model: String,
}

pub fn list(db: &Db) -> Result<Vec<Route>> {
    let conn = db.conn()?;
    let mut st = conn.prepare("SELECT role, provider_id, model FROM routing ORDER BY role")?;
    let rows = st.query_map([], |r| {
        Ok(Route { role: Role::parse(&r.get::<_, String>(0)?), provider_id: r.get(1)?, model: r.get(2)? })
    })?;
    let all: Vec<Route> = rows.collect::<rusqlite::Result<_>>()?;
    // Role of a newer version.
    Ok(all.into_iter().filter(|r| r.role != Role::Custom).collect())
}

/// `model`: provider and name, `None` to go back to the default model.
pub fn set(db: &Db, role: Role, model: Option<(i64, &str)>) -> Result<()> {
    let Some((provider, model)) = model else {
        db.conn()?.execute("DELETE FROM routing WHERE role = ?1", [role.as_str()])?;
        return Ok(());
    };
    if role == Role::Custom {
        return Err(CoreError::InvalidInput("The role “Other” is not a type of task: choose the model in each agent.".into()));
    }
    let model = model.trim();
    if model.is_empty() {
        return Err(CoreError::InvalidInput("Choose a model.".into()));
    }
    providers::get(db, provider)?;
    db.conn()?.execute(
        "INSERT INTO routing (role, provider_id, model) VALUES (?1, ?2, ?3)
         ON CONFLICT (role) DO UPDATE SET provider_id = excluded.provider_id, model = excluded.model",
        (role.as_str(), provider, model),
    )?;
    Ok(())
}

/// Model of an agent, or of its type of task.
pub(crate) fn model_of(agent: &Agent, routes: &[Route]) -> Option<(i64, String)> {
    let own = agent.spec.provider_id.zip(agent.spec.model.clone());
    own.or_else(|| routes.iter().find(|r| r.role == agent.spec.role).map(|r| (r.provider_id, r.model.clone())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents;
    use crate::providers::{ProviderInput, ProviderKind};
    use crate::storage::Storage;

    #[test]
    fn one_model_by_type_of_task() {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(tmp.path()).unwrap();
        let db = &st.config;
        let input = ProviderInput {
            id: None,
            kind: ProviderKind::Ollama,
            name: "P".into(),
            base_url: "http://h:1".into(),
            enabled: true,
            max_parallel: None,
        };
        let p = providers::upsert(db, &input).unwrap().id;
        assert!(list(db).unwrap().is_empty());
        set(db, Role::Coder, Some((p, "a"))).unwrap();
        set(db, Role::Coder, Some((p, " b "))).unwrap();
        set(db, Role::Planner, Some((p, "c"))).unwrap();
        let routes = list(db).unwrap();
        assert_eq!(routes.iter().map(|r| (r.role, r.model.as_str())).collect::<Vec<_>>(), [(Role::Coder, "b"), (Role::Planner, "c")]);

        assert_eq!(set(db, Role::Coder, Some((p, " "))).unwrap_err().code(), "invalid_input");
        assert_eq!(set(db, Role::Custom, Some((p, "a"))).unwrap_err().code(), "invalid_input");
        assert_eq!(set(db, Role::Coder, Some((99, "a"))).unwrap_err().code(), "not_found");

        let mut coder = agents::list(db).unwrap().remove(1);
        assert_eq!(model_of(&coder, &routes), Some((p, "b".into())));
        (coder.spec.provider_id, coder.spec.model) = (Some(p), Some("own".into()));
        assert_eq!(model_of(&coder, &routes), Some((p, "own".into())));
        assert_eq!(model_of(&agents::list(db).unwrap()[2], &routes), None);

        set(db, Role::Planner, None).unwrap();
        assert_eq!(list(db).unwrap().len(), 1);
        providers::delete(db, p).unwrap();
        assert!(list(db).unwrap().is_empty());
    }
}
