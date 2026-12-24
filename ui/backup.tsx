// Резервная копия — общий раздел экрана настроек приложений на kit: пароль копий, папка, автокопии и «Сделать
// копию» — на компьютере, восстановление из файла — везде. Команды — `kit_tauri::backup` (backup_status, …),
// одинаковые у всех приложений; что в копии и как это назвать — слова приложения ({@link BackupWords}).
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Bar, Cut, Seg } from './elements';
import { Icon } from './icons';

export type BackupEvery = 'day' | 'week' | 'off';
export type BackupLast = { at: number; path: string; auto: boolean; bytes: number; events: number };
export type BackupStatus = {
  desktop: boolean;
  password: boolean;
  dir: string;
  /** Папку выбрали (а не папка по умолчанию). */
  chosen: boolean;
  every: BackupEvery;
  /** Сколько автокопий хранится. */
  keep: number;
  last: BackupLast | null;
  /** Последняя копия с любого устройства: «секунды|устройство». */
  shared: string | null;
  error: string | null;
  running: boolean;
  /** Подключено облако: оно зашифровано тем же паролем. */
  cloud: boolean;
};
/** Счётчики приложения в копии: { lines: 1240 }. */
export type BackupCounts = Record<string, number>;
export type BackupInfo = { created: number; device: string; app: string; counts: BackupCounts; events: number; blobs: number; bytes: number };
export type BackupRestored = { events: number; blobs: number; counts: BackupCounts };

/** Команды копий: настоящие — {@link backupCommands}, в демо приложения — свои. */
export type BackupApi = {
  backupStatus: () => Promise<BackupStatus>;
  backupPassword: (password: string) => Promise<BackupStatus>;
  backupEvery: (every: BackupEvery) => Promise<BackupStatus>;
  /** Папка копий: путь или null — папка по умолчанию. */
  backupDir: (path: string | null) => Promise<BackupStatus>;
  backupPickDir: () => Promise<BackupStatus>;
  backupNow: () => Promise<BackupLast>;
  /** Загружает файл копии кусками (на телефоне его иначе не прочитать) и возвращает номер загрузки. */
  backupUpload: (file: File, progress?: (done: number) => void) => Promise<string>;
  /** Что в копии: проверяет пароль и файл целиком, ничего не меняя. */
  backupInspect: (id: string, password: string) => Promise<BackupInfo>;
  backupRestore: (id: string, password: string) => Promise<BackupRestored>;
  backupDiscard: (id: string) => Promise<void>;
  /** Автокопия сделана или не получилась — перечитать раздел. */
  onBackup: (listener: () => void) => Promise<() => void>;
};

const inApp = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
const isAndroid = inApp && /android/i.test(navigator.userAgent);
const isMobileApp = inApp && /android|iphone|ipad/i.test(navigator.userAgent);

/** Кусок файла строкой base64 (без начала «data:…,»). */
function base64Of(blob: Blob): Promise<string> {
  if (blob.size === 0) return Promise.resolve('');
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const url = String(reader.result);
      resolve(url.slice(url.indexOf(',') + 1));
    };
    reader.onerror = () => reject(reader.error ?? new Error('Не удалось прочитать файл'));
    reader.readAsDataURL(blob);
  });
}

/** Команды `kit_tauri::backup` приложения. */
export function backupCommands(): BackupApi {
  const call = async <T,>(cmd: string, args?: Record<string, unknown>) => (await import('@tauri-apps/api/core')).invoke<T>(cmd, args);
  // На Android Tauri передаёт с экрана только JSON: кусок едет строкой base64 — на треть длиннее, поэтому короче.
  const chunk = isAndroid ? 2 << 20 : 4 << 20;
  return {
    backupStatus: () => call<BackupStatus>('backup_status'),
    backupPassword: (password) => call<BackupStatus>('backup_password', { password }),
    backupEvery: (every) => call<BackupStatus>('backup_every', { every }),
    backupDir: (path) => call<BackupStatus>('backup_dir', { path }),
    backupPickDir: () => call<BackupStatus>('backup_pick_dir'),
    backupNow: () => call<BackupLast>('backup_now'),
    backupUpload: async (file, progress) => {
      const { invoke } = await import('@tauri-apps/api/core');
      let id = 'new';
      for (let at = 0; at < file.size || at === 0; at += chunk) {
        const blob = file.slice(at, at + chunk);
        const part = isAndroid ? { data: await base64Of(blob) } : new Uint8Array(await blob.arrayBuffer());
        const r = await invoke<{ id: string; size: number }>('backup_upload', part, { headers: { 'x-upload': id, 'x-offset': String(at) } });
        id = r.id;
        progress?.(r.size);
        if (file.size === 0) break;
      }
      return id;
    },
    backupInspect: (id, password) => call<BackupInfo>('backup_inspect', { id, password }),
    backupRestore: (id, password) => call<BackupRestored>('backup_restore', { id, password }),
    backupDiscard: (id) => call<void>('backup_discard', { id }),
    onBackup: async (listener) => (await import('@tauri-apps/api/event')).listen('backup', () => listener()),
  };
}

/** Копии понарошку — для демо приложения в браузере: файл не пишется, восстановление не работает. */
export function demoBackup({ name, ext, phone }: { name: string; ext: string; phone?: boolean }): BackupApi {
  const dir = `Документы/${name} — копии`;
  let st: BackupStatus = { desktop: !phone, password: false, dir, chosen: false, every: 'day', keep: 14, last: null, shared: null, error: null, running: false, cloud: false };
  const view = (): BackupStatus => ({ ...st, keep: st.every === 'week' ? 8 : 14 });
  const no = () => Promise.reject(new Error('В демо восстановление не работает'));
  return {
    backupStatus: async () => view(),
    backupPassword: async () => {
      st = { ...st, password: true };
      return view();
    },
    backupEvery: async (every) => {
      st = { ...st, every };
      return view();
    },
    backupDir: async (path) => {
      st = { ...st, dir: path ?? dir, chosen: !!path };
      return view();
    },
    backupPickDir: async () => view(),
    backupNow: async () => {
      await new Promise((r) => setTimeout(r, 400));
      const at = Math.floor(Date.now() / 1000);
      const last: BackupLast = { at, path: `${st.dir}/${name} копия.${ext}`, auto: false, bytes: 18_400, events: 42 };
      st = { ...st, last, shared: `${at}|Демо` };
      return last;
    },
    backupUpload: no,
    backupInspect: no,
    backupRestore: no,
    backupDiscard: async () => undefined,
    onBackup: async () => () => undefined,
  };
}

/** Чем приложения отличаются на этом экране. */
export type BackupWords = {
  /** Название и род: «пока „Доска“ открыта». */
  name: string;
  feminine: boolean;
  /** Расширение файла копии без точки. */
  ext: string;
  /** Что лежит в копии: «Все страницы, заметки и настройки». */
  what: string;
  /** Чего в ней нет и что ещё нужно знать — в конце первого абзаца. */
  note?: string;
  /** Что с телефона попадает в копии: «Записи телефона попадают». */
  phone: string;
  /** Счётчики копии словами: { lines: 12 } → ['12 строк']. Нулевые не показываются. */
  counts: (c: BackupCounts) => string[];
  /** Что ещё произойдёт после восстановления: «Письма загрузятся с серверов.» */
  afterRestore?: string;
  /** Приложение остаётся в трее — автокопии делаются и там. */
  tray?: boolean;
};

const NB = '\u00a0';
const MONTHS = ['января', 'февраля', 'марта', 'апреля', 'мая', 'июня', 'июля', 'августа', 'сентября', 'октября', 'ноября', 'декабря'];

/** Число со словом в нужной форме: countText(3, ['строка', 'строки', 'строк']) → «3 строки». */
export function countText(n: number, [one, few, many]: [string, string, string]): string {
  const m10 = n % 10;
  const m100 = n % 100;
  return `${n.toLocaleString('ru-RU')}${NB}${m10 === 1 && m100 !== 11 ? one : m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14) ? few : many}`;
}

/** «сегодня в 18:30», «вчера в 9:05», «7 ноября в 18:30», «7 ноября 2025 в 18:30». */
export function whenText(unix: number, now = Date.now()): string {
  const d = new Date(unix * 1000);
  const t = new Date(now);
  const time = `${d.getHours()}:${String(d.getMinutes()).padStart(2, '0')}`;
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(t) - day(d)) / 86400000);
  if (diff === 0) return `сегодня в ${time}`;
  if (diff === 1) return `вчера в ${time}`;
  const date = `${d.getDate()}${NB}${MONTHS[d.getMonth()]}` + (d.getFullYear() === t.getFullYear() ? '' : ` ${d.getFullYear()}`);
  return `${date} в ${time}`;
}

/** «1,2 ГБ», «12,4 МБ», «18 КБ». */
export function bytesText(n: number): string {
  const big = (unit: number, name: string) => (n / unit).toFixed(1).replace('.', ',') + NB + name;
  return n >= 1 << 30 ? big(1 << 30, 'ГБ') : n >= 1 << 20 ? big(1 << 20, 'МБ') : Math.max(1, Math.round(n / 1024)) + NB + 'КБ';
}

/** Последняя копия с любого устройства: «секунды|устройство». */
function sharedLast(v: string | null): { at: number; device: string } | null {
  if (!v) return null;
  const i = v.indexOf('|');
  const at = Number(i < 0 ? v : v.slice(0, i));
  return Number.isFinite(at) && at > 0 ? { at, device: i < 0 ? '' : v.slice(i + 1) } : null;
}

const EVERY: [BackupEvery, string][] = [
  ['day', 'Каждый день'],
  ['week', 'Раз в неделю'],
  ['off', 'Выключены'],
];

type Shared = { api: BackupApi; words: BackupWords; message: (e: unknown) => string; toast: (text: string) => void };

/** Загрузка выбранного файла, пароль, что в копии и восстановление — на компьютере и на телефоне. */
function Restore({ api, words, message, toast, first, pick, onRestored, onClose }: Shared & { first: File; pick: () => Promise<File | null>; onRestored: () => void; onClose: () => void }) {
  const [file, setFile] = useState(first);
  const [step, setStep] = useState<'upload' | 'password' | 'check' | 'preview' | 'restore'>('upload');
  const [id, setId] = useState<string | null>(null);
  const [done, setDone] = useState(0);
  const [password, setPassword] = useState('');
  const [info, setInfo] = useState<BackupInfo | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    setStep('upload');
    setInfo(null);
    setDone(0);
    setError(null);
    api.backupUpload(file, (d) => alive && setDone(d)).then(
      (got) => {
        // Выбрали другой файл, пока этот загружался, — его загрузка не нужна.
        if (!alive) return void api.backupDiscard(got).catch(() => undefined);
        setId(got);
        setStep('password');
      },
      (e) => alive && setError(message(e)),
    );
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [file]);

  const discard = () => {
    if (id) api.backupDiscard(id).catch(() => undefined);
  };
  const cancel = () => {
    discard();
    onClose();
  };
  const another = async () => {
    const f = await pick();
    if (!f) return;
    discard();
    setId(null);
    setFile(f);
  };
  const check = async () => {
    if (!id) return;
    setError(null);
    setStep('check');
    try {
      setInfo(await api.backupInspect(id, password));
      setStep('preview');
    } catch (e) {
      setStep('password');
      setError(message(e));
    }
  };
  const restore = async () => {
    if (!id) return;
    setError(null);
    setStep('restore');
    try {
      const r = await api.backupRestore(id, password);
      onRestored();
      const added = words.counts(r.counts);
      toast(r.events === 0 && r.blobs === 0 ? 'Всё из копии уже было на устройстве' : 'Восстановлено: ' + (added.length ? added.join(', ') : countText(r.events, ['изменение', 'изменения', 'изменений'])));
      setPassword('');
      onClose();
    } catch (e) {
      setStep('preview');
      setError(message(e));
    }
  };

  return (
    <div className="restore stack-s" role="group" aria-label="Восстановление из копии">
      <div className="restore-head">
        <span className="restore-name">{file.name}</span>
        <button type="button" className="icon-btn" aria-label="Закрыть восстановление" onClick={cancel} disabled={step === 'restore'}>
          <Icon name="x" size={20} stroke={2} />
        </button>
      </div>
      {step === 'upload' && !error && (
        <div className="stack-s">
          <Bar pct={file.size ? Math.round((done / file.size) * 100) : 0} />
          <span className="small muted">
            Загружаю файл: {bytesText(done)} из {bytesText(file.size)}
          </span>
        </div>
      )}
      {(step === 'password' || step === 'check') && (
        <form
          className="key-form"
          onSubmit={(e) => {
            e.preventDefault();
            check();
          }}
        >
          <label className="field">
            <span>Пароль этой копии</span>
            <input type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} disabled={step === 'check'} autoFocus />
          </label>
          <div className="key-actions">
            <button type="submit" className="btn line small" disabled={!password || step === 'check'}>
              {step === 'check' ? 'Проверяю копию…' : 'Открыть копию'}
            </button>
          </div>
        </form>
      )}
      {(step === 'preview' || step === 'restore') && info && (
        <div className="stack-s">
          <div className="row block">
            <span>
              Копия от {whenText(info.created)}
              {info.device ? `, «${info.device}»` : ''}
            </span>
            <span className="small muted">
              {[...words.counts(info.counts), bytesText(info.bytes)].join(' · ')}
              {info.app ? ` · «${words.name}» ${info.app}` : ''}
            </span>
          </div>
          <p className="small muted">
            Записи из копии добавятся к нынешним: ничего не пропадёт и не задвоится. То, что удалили или поправили уже после копии, так и останется.{words.afterRestore ? ` ${words.afterRestore}` : ''}
          </p>
          <div className="key-actions">
            <button type="button" className="btn primary small" onClick={restore} disabled={step === 'restore'}>
              {step === 'restore' ? 'Восстанавливаю…' : 'Восстановить'}
            </button>
            <button type="button" className="link-btn" onClick={cancel} disabled={step === 'restore'}>
              Отмена
            </button>
          </div>
        </div>
      )}
      {error && <p className="small warn-text">{error}</p>}
      {(step === 'upload' || step === 'password') && (error || step === 'password') && (
        <button type="button" className="link-btn" onClick={another}>
          Выбрать другой файл
        </button>
      )}
    </div>
  );
}

/** Пароль копий: два поля, не короче восьми символов. */
function PasswordForm({ api, message, first, cloud, onSaved, onCancel }: Pick<Shared, 'api' | 'message'> & { first: boolean; cloud: boolean; onSaved: (s: BackupStatus) => void; onCancel?: () => void }) {
  const [a, setA] = useState('');
  const [b, setB] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const save = async () => {
    if ([...a].length < 8) return setError('Пароль копий — не короче 8 символов');
    if (a !== b) return setError('Пароли не совпадают');
    setBusy(true);
    setError(null);
    try {
      const s = await api.backupPassword(a);
      setA('');
      setB('');
      onSaved(s);
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form
      className="key-form"
      aria-label="Пароль копий"
      onSubmit={(e) => {
        e.preventDefault();
        save();
      }}
    >
      <p className="small muted">
        Не короче 8 символов, лучше — фраза из нескольких слов. Пароль нигде не хранится и не восстанавливается: забудете — копию не открыть.
        {first ? '' : ' Прежние копии открываются прежним паролем.'}
        {cloud
          ? ' Этим же паролем зашифровано облако: новый пароль уйдёт туда при ближайшем обмене. Если старый пароль мог узнать кто-то ещё, после смены отключите облако с удалением данных и подключите снова — сменится и ключ облака.'
          : ''}
      </p>
      <label className="field">
        <span>Пароль копий</span>
        <input type="password" autoComplete="new-password" value={a} onChange={(e) => setA(e.target.value)} />
      </label>
      <label className="field">
        <span>Ещё раз</span>
        <input type="password" autoComplete="new-password" value={b} onChange={(e) => setB(e.target.value)} />
      </label>
      {error && <p className="small warn-text">{error}</p>}
      <div className="key-actions">
        <button type="submit" className="btn line small" disabled={busy || !a || !b}>
          {busy ? 'Сохраняю…' : first ? 'Задать пароль' : 'Сменить пароль'}
        </button>
        {onCancel && (
          <button type="button" className="link-btn" onClick={onCancel} disabled={busy}>
            Отмена
          </button>
        )}
      </div>
    </form>
  );
}

/** Раздел «Резервная копия». `locked` — ответ команд, пока приложение заблокировано (его не показываем), `wrap` —
 * свой заголовок раздела (по умолчанию — раздел под катом), `demo` — копии понарошку. */
export function BackupSection({
  api,
  words,
  message,
  toast,
  onRestored,
  locked,
  demo,
  wrap,
}: Shared & {
  /** Записи из копии легли в базу — перечитать экраны. */
  onRestored: () => void;
  locked?: string;
  demo?: boolean;
  wrap?: (hint: string | undefined, children: ReactNode) => ReactNode;
}) {
  const [st, setSt] = useState<BackupStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [changing, setChanging] = useState(false);
  const [making, setMaking] = useState(false);
  const [restoring, setRestoring] = useState<File | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const waiting = useRef<((f: File | null) => void) | null>(null);
  const fail = (e: unknown) => {
    if (message(e) !== locked) setError(message(e));
  };

  const load = () => api.backupStatus().then(setSt, fail);
  useEffect(() => {
    load();
    // Автокопия сделана, не получилась или облако задало пароль копий — перечитать.
    const un = api.onBackup(load).catch(() => () => undefined);
    return () => {
      un.then((f) => f());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Окно выбора файла открывается прямо по нажатию — иначе система его не покажет.
  const pick = () =>
    new Promise<File | null>((resolve) => {
      waiting.current = resolve;
      if (input.current) {
        input.current.value = '';
        input.current.click();
      }
    });
  const startRestore = async () => {
    const f = await pick();
    if (f) setRestoring(f);
  };

  const act = async (p: Promise<BackupStatus>) => {
    setError(null);
    try {
      setSt(await p);
    } catch (e) {
      fail(e);
    }
  };
  const now = async () => {
    setMaking(true);
    setError(null);
    try {
      const last = await api.backupNow();
      toast('Копия сохранена и проверена: ' + last.path);
    } catch (e) {
      fail(e);
    } finally {
      setMaking(false);
      load();
    }
  };

  const desktop = st ? st.desktop : !isMobileApp;
  const shared = sharedLast(st?.shared ?? null);
  const lastText = st?.last ? whenText(st.last.at) : shared ? `${whenText(shared.at)}${shared.device ? `, «${shared.device}»` : ''}` : null;
  const hint = !st ? undefined : !desktop ? (lastText ? `копия ${lastText}` : undefined) : !st.password ? 'пароль не задан' : st.every === 'off' ? 'автокопии выключены' : st.every === 'week' ? 'раз в неделю' : 'каждый день';
  const working = words.tray ? `пока «${words.name}» работает — и в трее` : `пока «${words.name}» ${words.feminine ? 'открыта' : 'открыт'}`;

  const content = (
    <>
      <input
        ref={input}
        type="file"
        hidden
        // Файл копии на телефоне система не знает — показываем все файлы.
        accept={isMobileApp ? undefined : `.${words.ext}`}
        onChange={(e) => {
          const f = e.target.files?.[0] ?? null;
          waiting.current?.(f);
          waiting.current = null;
        }}
      />
      {desktop ? (
        <>
          <p className="small muted">
            {words.what} — в одном файле, зашифрованном паролем копий. Файл открывается по паролю на любом компьютере или телефоне, где стоит «{words.name}».{words.note ? ` ${words.note}` : ''}
          </p>
          <div className="row">
            <span>Последняя копия</span>
            <span className="row-val">
              {lastText ?? <span className="warn-text">ещё не было</span>}
              {st?.last && <span className="small muted backup-sub">{(st.last.auto ? 'автокопия' : 'по кнопке') + ', ' + bytesText(st.last.bytes)}</span>}
            </span>
          </div>
          {st?.error && <p className="small warn-text">Автокопия не получилась: {st.error}</p>}

          <div className="row">
            <span className="row-label">
              <span>Пароль копий</span>
              <span className={'small ' + (st && !st.password ? 'warn-text' : 'muted')}>{st ? (st.password ? (st.cloud ? 'Задан, им же зашифровано облако' : 'Задан') : 'Не задан — без него копии не делаются') : '…'}</span>
            </span>
            {st?.password && !changing && (
              <button type="button" className="btn line small" onClick={() => setChanging(true)}>
                Сменить
              </button>
            )}
          </div>
          {st && (!st.password || changing) && (
            <PasswordForm
              api={api}
              message={message}
              first={!st.password}
              cloud={st.cloud}
              onSaved={(s) => {
                setSt(s);
                setChanging(false);
                toast(st.password ? 'Пароль копий сменён' : 'Пароль копий задан: копии будут делаться сами');
              }}
              onCancel={st.password ? () => setChanging(false) : undefined}
            />
          )}

          <div className="row">
            <span className="row-label backup-dir">
              <span>Папка</span>
              <span className="small muted">{st?.dir ?? '…'}</span>
              {st && !st.chosen && <span className="small muted">По умолчанию. Выберите папку Яндекс Диска на компьютере — копии сами уйдут в облако.</span>}
              {st?.chosen && (
                <button type="button" className="link-btn" onClick={() => act(api.backupDir(null))}>
                  Вернуть папку по умолчанию
                </button>
              )}
            </span>
            <button type="button" className="btn line small" onClick={() => act(api.backupPickDir())}>
              Выбрать папку
            </button>
          </div>

          <div className="stack-s">
            <span className="small muted">Автокопии</span>
            <Seg label="Как часто делать автокопию" value={st?.every ?? 'day'} options={EVERY} onChange={(v) => act(api.backupEvery(v))} small />
            <p className="small muted">
              {st?.every === 'off' ? 'Только по кнопке «Сделать копию».' : `${st?.every === 'week' ? 'Раз в неделю' : 'Раз в день'}, ${working}. Хранятся последние ${st?.keep ?? 14}, старые удаляются сами.`}
            </p>
          </div>

          <div className="key-actions">
            <button type="button" className="btn primary small" disabled={!st?.password || making || st?.running} onClick={now}>
              {making || st?.running ? 'Делаю копию…' : 'Сделать копию'}
            </button>
            {!restoring && (
              <button type="button" className="btn line small" onClick={startRestore}>
                Восстановить из копии
              </button>
            )}
          </div>
        </>
      ) : (
        <>
          <p className="small muted">
            Копии делает «{words.name}» на компьютере: задайте там пароль копий. {words.phone} в копию после обмена по Wi-Fi или через облако, а новый телефон получит всё обратно от компьютера, из облака или из файла копии.
          </p>
          <div className="row">
            <span>Последняя копия</span>
            <span className="row-val">{lastText ?? <span className="warn-text">ещё не было</span>}</span>
          </div>
          {!restoring && (
            <div className="row">
              <span className="row-label">
                <span>Восстановить из файла</span>
                <span className="small muted">Если компьютера нет под рукой: скачайте файл копии на телефон</span>
              </span>
              <button type="button" className="btn line small" onClick={startRestore}>
                Выбрать файл
              </button>
            </div>
          )}
        </>
      )}
      {restoring && (
        <Restore key={restoring.name + restoring.size + restoring.lastModified} api={api} words={words} message={message} toast={toast} first={restoring} pick={pick} onRestored={onRestored} onClose={() => setRestoring(null)} />
      )}
      {error && <p className="small warn-text">{error}</p>}
      {demo && <p className="small muted">В демо копия делается понарошку, а восстановление не работает.</p>}
    </>
  );
  return wrap ? (
    <>{wrap(hint, content)}</>
  ) : (
    <Cut id="backup" title="Резервная копия" hint={hint}>
      {content}
    </Cut>
  );
}
