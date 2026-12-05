// Обновления — общая часть приложений на kit: проверка новой версии при запуске и раз в 6 часов, сообщение
// «Доступна версия X — Обновить» поверх экрана и раздел настроек «Обновления». Команды — плагин kit-update
// (crates/kit-update): выпуски на GitHub, на компьютере — плагин обновлений Tauri, на Android — установка APK.
import { useEffect, useSyncExternalStore, type ReactNode } from 'react';
import { Bar, Cut } from './elements';
import { agoText } from './wifi';

export type UpdateFound = { version: string; notes: string };
export type UpdateChecked = { current: string; update: UpdateFound | null };
export type UpdateProgress = { done: number; total: number | null };

/** Команды обновлений: настоящие — {@link updateCommands}, в демо приложения — свои. */
export type UpdateApi = {
  updateCurrent: () => Promise<string>;
  updateCheck: () => Promise<UpdateChecked>;
  updateInstall: () => Promise<void>;
  onUpdateProgress: (listener: (p: UpdateProgress) => void) => Promise<() => void>;
};

/** Команды плагина kit-update (в разрешениях приложения — `kit-update:default`). */
export function updateCommands(): UpdateApi {
  const call = async <T,>(cmd: string) => (await import('@tauri-apps/api/core')).invoke<T>(`plugin:kit-update|${cmd}`);
  return {
    updateCurrent: () => call<string>('current'),
    updateCheck: () => call<UpdateChecked>('check'),
    updateInstall: () => call<void>('install'),
    onUpdateProgress: async (listener) => (await import('@tauri-apps/api/event')).listen<UpdateProgress>('kit-update://progress', (ev) => listener(ev.payload)),
  };
}

/** Через сколько после запуска проверить и как часто проверять дальше. */
const FIRST_MS = 15_000;
const EVERY_MS = 6 * 60 * 60 * 1000;

/** Что с обновлением сейчас. Одно на всё приложение: сообщение и раздел настроек показывают одно и то же. */
export type UpdateView = {
  current: string | null;
  found: UpdateFound | null;
  checking: boolean;
  /** Когда проверяли (секунды Unix). */
  checkedAt: number | null;
  checkError: string | null;
  /** download — скачивается; opened — Android открыл установку; failed — не вышло. */
  phase: 'idle' | 'download' | 'opened' | 'failed';
  progress: UpdateProgress | null;
  installError: string | null;
  /** Версия, для которой нажали «Позже»: сообщение о ней больше не показывается до перезапуска. */
  later: string | null;
  /** Открыт раздел настроек «Обновления»: там то же самое, сообщение поверх экрана не нужно. */
  inSettings: number;
};

let view: UpdateView = { current: null, found: null, checking: false, checkedAt: null, checkError: null, phase: 'idle', progress: null, installError: null, later: null, inSettings: 0 };
const listeners = new Set<() => void>();
function set(patch: Partial<UpdateView>) {
  view = { ...view, ...patch };
  listeners.forEach((l) => l());
}
function subscribe(l: () => void) {
  listeners.add(l);
  return () => {
    listeners.delete(l);
  };
}

const text = (e: unknown) => (typeof e === 'string' ? e : e instanceof Error ? e.message : String(e));
const isAndroid = () => typeof navigator !== 'undefined' && /android/i.test(navigator.userAgent);
const mb = (bytes: number) => `${(bytes / 1048576).toFixed(1).replace('.', ',')} МБ`;

/** Проверить сейчас (кнопка в настройках, при запуске и по расписанию). */
export async function checkUpdate(api: UpdateApi): Promise<void> {
  if (view.checking) return;
  set({ checking: true });
  try {
    const r = await api.updateCheck();
    // Вышла другая версия — прежние «не вышло» и «установка открыта» к ней не относятся.
    const other = r.update?.version !== view.found?.version && view.phase !== 'download';
    set({ checking: false, checkedAt: Math.floor(Date.now() / 1000), checkError: null, current: r.current, found: r.update, ...(other ? { phase: 'idle', installError: null } : {}) });
  } catch (e) {
    set({ checking: false, checkedAt: Math.floor(Date.now() / 1000), checkError: text(e) });
  }
}

/** Скачать и поставить найденное. Компьютер закрывает приложение и открывает новую версию; Android открывает установку. */
export async function installUpdate(api: UpdateApi): Promise<void> {
  if (view.phase === 'download') return;
  set({ phase: 'download', progress: null, installError: null });
  let stop: (() => void) | null = null;
  try {
    stop = await api.onUpdateProgress((progress) => set({ progress }));
    await api.updateInstall();
    set({ phase: 'opened', progress: null });
  } catch (e) {
    set({ phase: 'failed', progress: null, installError: text(e) });
  } finally {
    stop?.();
  }
}

let started = false;

/** Проверки по расписанию: через 15 секунд после запуска, затем раз в 6 часов. Второй вызов ничего не делает. */
export function startUpdates(api: UpdateApi) {
  if (started) return;
  started = true;
  api.updateCurrent().then(
    (current) => set({ current }),
    () => undefined,
  );
  window.setTimeout(() => void checkUpdate(api), FIRST_MS);
  window.setInterval(() => void checkUpdate(api), EVERY_MS);
  // Телефон усыпляет приложение в фоне вместе с таймерами: вернулись к нему — проверим, если давно не проверяли.
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible' && view.checkedAt !== null && Date.now() / 1000 - view.checkedAt > EVERY_MS / 1000) void checkUpdate(api);
  });
}

/** Что с обновлением — для своих экранов приложения. */
export function useUpdate(): UpdateView {
  return useSyncExternalStore(subscribe, () => view);
}

/** Кнопки и ход установки — одни и те же в сообщении и в разделе настроек. */
function InstallControls({ api, v, onLater }: { api: UpdateApi; v: UpdateView; onLater?: () => void }) {
  if (v.phase === 'download') {
    const p = v.progress;
    const pct = p?.total ? Math.min(100, Math.round((p.done / p.total) * 100)) : null;
    const what = pct !== null ? `${pct}%` : p ? mb(p.done) : '';
    return (
      <div className="update-progress">
        <span className="small muted">Скачиваю обновление… {what}</span>
        <Bar pct={pct ?? 0} label={`Скачано ${what || '0%'}`} />
      </div>
    );
  }
  return (
    <>
      {v.phase === 'opened' && <p className="small muted">Подтвердите установку в окне Android. Закрыли его — нажмите «Обновить» ещё раз.</p>}
      {v.phase === 'failed' && v.installError && <p className="small warn-text">Не удалось обновить: {v.installError}</p>}
      <div className="key-actions">
        <button type="button" className="btn primary small" onClick={() => void installUpdate(api)}>
          {v.phase === 'failed' ? 'Ещё раз' : 'Обновить'}
        </button>
        {onLater && (
          <button type="button" className="link-btn" onClick={onLater}>
            Позже
          </button>
        )}
      </div>
    </>
  );
}

/**
 * «Доступна версия X — Обновить» поверх экрана: на телефоне — сверху, на компьютере — в правом нижнем углу.
 * Приложение показывает его, когда открыто (не на экране входа); он же запускает проверки по расписанию.
 */
export function UpdateNotice({ api }: { api: UpdateApi }) {
  const v = useUpdate();
  useEffect(() => startUpdates(api), [api]);
  if (!v.found || v.later === v.found.version || v.inSettings > 0) return null;
  return (
    <div className="update-notice" role="status" aria-label="Обновление">
      <p className="update-title">Доступна версия {v.found.version}</p>
      {v.found.notes && v.phase === 'idle' && <p className="small muted update-notes">{v.found.notes}</p>}
      <InstallControls api={api} v={v} onLater={v.phase === 'download' ? undefined : () => set({ later: v.found!.version })} />
    </div>
  );
}

/** Отмечает, что раздел настроек открыт (его содержимое на экране), — пока он открыт, сообщения поверх нет. */
function Shown() {
  useEffect(() => {
    set({ inSettings: view.inSettings + 1 });
    return () => set({ inSettings: view.inSettings - 1 });
  }, []);
  return null;
}

/** Раздел настроек «Обновления»: версия, проверка по кнопке, установка. `wrap` — свой заголовок раздела. */
export function UpdateSection({ api, wrap }: { api: UpdateApi; wrap?: (hint: string | undefined, children: ReactNode) => ReactNode }) {
  const v = useUpdate();
  useEffect(() => startUpdates(api), [api]);
  const hint = v.found ? `есть версия ${v.found.version}` : v.current ? `версия ${v.current}` : undefined;
  const content = (
    <>
      <Shown />
      <div className="row">
        <span className="muted">Версия</span>
        <span className="row-val num">{v.current ?? '…'}</span>
      </div>
      {v.found ? (
        <div className="paircard stack-s">
          <p className="update-title">Доступна версия {v.found.version}</p>
          {v.found.notes && <p className="small muted">{v.found.notes}</p>}
          <InstallControls api={api} v={v} />
        </div>
      ) : (
        !v.checking && !v.checkError && v.checkedAt !== null && <p className="small muted">Проверено {agoText(v.checkedAt)}: это последняя версия.</p>
      )}
      {v.checkError && <p className="small warn-text">Не удалось проверить: {v.checkError}</p>}
      <div className="key-actions">
        <button type="button" className="btn line small" disabled={v.checking || v.phase === 'download'} onClick={() => void checkUpdate(api)}>
          {v.checking ? 'Проверяю…' : 'Проверить обновления'}
        </button>
      </div>
      <p className="small muted3">
        Новые версии проверяются при запуске и раз в 6 часов, ставятся — только после «Обновить».
        {isAndroid() ? ' Android попросит подтвердить установку, а в первый раз — разрешить установку приложений из этого источника.' : ' На время установки приложение закроется и откроется уже новой версией.'}
      </p>
    </>
  );
  return wrap ? (
    <>{wrap(hint, content)}</>
  ) : (
    <Cut id="update" title="Обновления" hint={hint}>
      {content}
    </Cut>
  );
}
