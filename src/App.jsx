import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import "./App.css";

/** Уникальные имена процессов из списка сессий (порядок сохраняем). */
function uniqueNames(sessions) {
  const seen = new Set();
  const out = [];
  for (const s of sessions) {
    if (!seen.has(s.name)) {
      seen.add(s.name);
      out.push(s.name);
    }
  }
  return out;
}

export default function App() {
  const [hotkey, setHotkey] = useState("Ctrl+Alt+S");
  const [permissiveHotkeys, setPermissiveHotkeys] = useState(false);
  const [sessions, setSessions] = useState([]);
  const [selected, setSelected] = useState(new Set());
  const [levelA, setLevelA] = useState(100);
  const [levelB, setLevelB] = useState(10);
  const [status, setStatus] = useState("");
  const [err, setErr] = useState("");

  const to01 = (pct) => Math.min(100, Math.max(0, pct)) / 100;

  const syncBackend = useCallback(
    async (sel, aPct, bPct) => {
      await invoke("sync_runtime_state", {
        selected: [...sel],
        levelA: to01(aPct),
        levelB: to01(bPct),
      });
    },
    []
  );

  const applyA = useCallback(
    async (sel, aPct) => {
      const v = to01(aPct);
      for (const name of sel) {
        await invoke("set_volume", { processName: name, vol: v });
      }
    },
    []
  );

  const applyB = useCallback(
    async (sel, bPct) => {
      const v = to01(bPct);
      for (const name of sel) {
        await invoke("set_volume", { processName: name, vol: v });
      }
    },
    []
  );

  const registerHotkeysBackend = useCallback(async (vol, permissive) => {
    await invoke("register_hotkeys", {
      volumeHotkey: vol,
      permissiveHotkeys: permissive,
    });
  }, []);

  useEffect(() => {
    let unlisten;
    (async () => {
      unlisten = await listen("toggle-error", (e) => {
        setErr(String(e.payload ?? "ошибка переключения"));
      });
    })();
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  useEffect(() => {
    (async () => {
      try {
        const cfg = await invoke("load_config");
        setHotkey(cfg.hotkey ?? "Ctrl+Alt+S");
        setPermissiveHotkeys(Boolean(cfg.permissive_hotkeys));
        setLevelA(Math.round((cfg.level_a ?? 1) * 100));
        setLevelB(Math.round((cfg.level_b ?? 0.1) * 100));
        setSelected(new Set(cfg.selected ?? []));
        await syncBackend(
          new Set(cfg.selected ?? []),
          Math.round((cfg.level_a ?? 1) * 100),
          Math.round((cfg.level_b ?? 0.1) * 100)
        );
        await registerHotkeysBackend(
          cfg.hotkey ?? "Ctrl+Alt+S",
          Boolean(cfg.permissive_hotkeys)
        );
        setStatus("Конфиг загружен");
      } catch (e) {
        setErr(String(e));
      }
    })();
  }, [syncBackend, registerHotkeysBackend]);

  async function refreshSessions() {
    setErr("");
    try {
      const list = await invoke("get_sessions");
      setSessions(list);
      setStatus("Список обновлён");
    } catch (e) {
      setErr(String(e));
    }
  }

  async function toggleName(name) {
    const next = new Set(selected);
    if (next.has(name)) next.delete(name);
    else next.add(name);
    setSelected(next);
    try {
      await syncBackend(next, levelA, levelB);
    } catch (e) {
      setErr(String(e));
    }
  }

  async function onLevelAChange(next) {
    setLevelA(next);
    setErr("");
    try {
      await syncBackend(selected, next, levelB);
      await applyA(selected, next);
    } catch (e) {
      setErr(String(e));
    }
  }

  async function onLevelBChange(next) {
    setLevelB(next);
    setErr("");
    try {
      await syncBackend(selected, levelA, next);
      await applyB(selected, next);
    } catch (e) {
      setErr(String(e));
    }
  }

  async function saveAll() {
    setErr("");
    try {
      const cfg = {
        hotkey,
        permissive_hotkeys: permissiveHotkeys,
        selected: [...selected],
        level_a: to01(levelA),
        level_b: to01(levelB),
      };
      await invoke("save_config", { cfg });
      await registerHotkeysBackend(hotkey, permissiveHotkeys);
      setStatus("Сохранено");
    } catch (e) {
      setErr(String(e));
    }
  }

  async function applyHotkeyOnly() {
    setErr("");
    try {
      await registerHotkeysBackend(hotkey, permissiveHotkeys);
      setStatus("Хоткей зарегистрирован");
    } catch (e) {
      setErr(String(e));
    }
  }

  async function onPermissiveChange(checked) {
    setPermissiveHotkeys(checked);
    setErr("");
    try {
      await registerHotkeysBackend(hotkey, checked);
    } catch (e) {
      setErr(String(e));
    }
  }

  const names = uniqueNames(sessions);

  return (
    <div className="app">
      <header className="header">
        <h1>Volume Toggle</h1>
        <p className="muted">
          Горячая клавиша переключает выбранные приложения между уровнем A и B.
        </p>
      </header>

      <section className="card">
        <h2>Глобальный хоткей</h2>
        <div className="row">
          <label className="grow">
            Громкость A/B
            <input
              className="input"
              value={hotkey}
              onChange={(e) => setHotkey(e.target.value)}
              placeholder="Ctrl+Alt+S"
            />
          </label>
        </div>
        <label className="row" style={{ marginTop: "0.75rem", alignItems: "center", gap: "0.5rem" }}>
          <input
            type="checkbox"
            checked={permissiveHotkeys}
            onChange={(e) => onPermissiveChange(e.target.checked)}
          />
          <span>
            Срабатывать при удержании других клавиш (для игр; использует низкоуровневый хук Windows —
            возможны конфликты с античитами)
          </span>
        </label>
        <div className="row" style={{ marginTop: "0.75rem" }}>
          <button type="button" className="btn secondary" onClick={applyHotkeyOnly}>
            Применить хоткей
          </button>
        </div>
        <p className="hint">
          Формат: <code>Ctrl+Alt+S</code>, <code>`</code>, <code>F9</code> (регистр не важен).
        </p>
      </section>

      <section className="card">
        <div className="row spread">
          <h2>Аудио-сессии</h2>
          <button type="button" className="btn" onClick={refreshSessions}>
            Обновить
          </button>
        </div>
        <div className="table-wrap">
          <table className="table">
            <thead>
              <tr>
                <th />
                <th>Процесс</th>
                <th>PID</th>
                <th>Громкость</th>
              </tr>
            </thead>
            <tbody>
              {sessions.length === 0 ? (
                <tr>
                  <td colSpan={4} className="muted">
                    Нажмите «Обновить», чтобы загрузить список.
                  </td>
                </tr>
              ) : (
                sessions.map((s) => (
                  <tr key={`${s.name}-${s.pid}`}>
                    <td>
                      <input
                        type="checkbox"
                        checked={selected.has(s.name)}
                        onChange={() => toggleName(s.name)}
                      />
                    </td>
                    <td>{s.name}</td>
                    <td>{s.pid}</td>
                    <td>{Math.round(s.volume * 100)}%</td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
        {names.length > 0 && (
          <p className="hint">
            Выбрано имён: {names.filter((n) => selected.has(n)).length} из{" "}
            {names.length}
          </p>
        )}
      </section>

      <section className="card">
        <h2>Уровни</h2>
        <div className="slider-block">
          <label>
            Уровень A (нормальный), %
            <div className="row">
              <input
                type="range"
                min={0}
                max={100}
                value={levelA}
                onChange={(e) => onLevelAChange(Number(e.target.value))}
              />
              <input
                type="number"
                min={0}
                max={100}
                className="input num"
                value={levelA}
                onChange={(e) => onLevelAChange(Number(e.target.value) || 0)}
              />
            </div>
          </label>
        </div>
        <div className="slider-block">
          <label>
            Уровень B (тихий), %
            <div className="row">
              <input
                type="range"
                min={0}
                max={100}
                value={levelB}
                onChange={(e) => onLevelBChange(Number(e.target.value))}
              />
              <input
                type="number"
                min={0}
                max={100}
                className="input num"
                value={levelB}
                onChange={(e) => onLevelBChange(Number(e.target.value) || 0)}
              />
            </div>
          </label>
        </div>
      </section>

      <div className="footer row spread">
        <button type="button" className="btn primary" onClick={saveAll}>
          Сохранить
        </button>
        {status && <span className="ok">{status}</span>}
        {err && <span className="bad">{err}</span>}
      </div>
    </div>
  );
}
