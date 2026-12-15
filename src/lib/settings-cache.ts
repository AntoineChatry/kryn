// In-memory mirror of persisted settings (config.db).
// Loaded once at startup so components can read settings synchronously; writes update
// the cache immediately and are coalesced per key before being sent to the backend.

export interface SettingsBackend {
  list(prefix: string): Promise<Record<string, unknown>>;
  set(key: string, value: unknown): Promise<void>;
  delete(key: string): Promise<boolean>;
}

export interface SettingsCache {
  load(prefix: string): Promise<void>;
  get<T>(key: string, fallback: T): T;
  set(key: string, value: unknown): void;
  remove(key: string): Promise<void>;
  /** Sends pending writes now. */
  flush(): Promise<void>;
}

export function createSettingsCache(
  backend: SettingsBackend,
  onError: (key: string, error: unknown) => void,
  delayMs = 300,
): SettingsCache {
  const values = new Map<string, unknown>();
  const pending = new Map<string, ReturnType<typeof setTimeout>>();

  const write = async (key: string) => {
    pending.delete(key);
    try {
      await backend.set(key, values.get(key));
    } catch (e) {
      onError(key, e);
    }
  };

  return {
    async load(prefix) {
      const all = await backend.list(prefix);
      for (const [k, v] of Object.entries(all)) values.set(k, v);
    },
    get<T>(key: string, fallback: T): T {
      return values.has(key) ? (values.get(key) as T) : fallback;
    },
    set(key, value) {
      values.set(key, value);
      const t = pending.get(key);
      if (t) clearTimeout(t);
      pending.set(key, setTimeout(() => void write(key), delayMs));
    },
    async remove(key) {
      const t = pending.get(key);
      if (t) clearTimeout(t);
      pending.delete(key);
      values.delete(key);
      try {
        await backend.delete(key);
      } catch (e) {
        onError(key, e);
      }
    },
    async flush() {
      const keys = [...pending.keys()];
      for (const k of keys) clearTimeout(pending.get(k));
      await Promise.all(keys.map(write));
    },
  };
}
