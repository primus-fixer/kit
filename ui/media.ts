// Снимки и печать — общие для приложений на kit: выбор и камера, уменьшение до JPEG, печать страницы.
// На телефоне часть работы делает Android (модуль `tauri-plugin-kit-media`, разрешение `kit-media:default`).

const inApp = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
const isAndroid = inApp && /android/i.test(navigator.userAgent);
const call = async <T>(cmd: string, args: Record<string, unknown>) => (await import('@tauri-apps/api/core')).invoke<T>(`plugin:kit-media|${cmd}`, args);

/** Окно выбора файлов; `capture` — на телефоне сразу камера. Отменили — пусто. */
export function pickFiles({ accept, capture, multiple }: { accept: string; capture?: boolean; multiple?: boolean }): Promise<File[]> {
  return new Promise((resolve) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = accept;
    if (capture) input.setAttribute('capture', 'environment');
    input.multiple = !!multiple;
    input.style.display = 'none';
    const finish = () => {
      input.remove();
      resolve([...(input.files ?? [])]);
    };
    input.addEventListener('change', finish);
    // Отмену WebView присылает не всегда: тогда обещание остаётся без ответа, на экране это ничего не держит.
    input.addEventListener('cancel', finish);
    document.body.append(input);
    input.click();
  });
}

/** Картинки из того, что выбрали, вставили или перетащили. HEIC многие системы присылают без типа. */
export const imagesOf = (files: Iterable<File> | null | undefined): File[] => [...(files ?? [])].filter((f) => f.type.startsWith('image/') || (!f.type && /\.hei[cf]$/i.test(f.name)));

const base64 = (url: string) => url.slice(url.indexOf(',') + 1);

function load(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = reject;
    img.src = src;
  });
}

/** Открывает снимок из файла: то, что показывает сам браузер, — JPEG, PNG, WebP. */
export async function openImage(file: Blob): Promise<HTMLImageElement> {
  const url = URL.createObjectURL(file);
  try {
    return await load(url);
  } catch {
    throw 'Снимок не открылся: подходят JPEG, PNG и WebP';
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** JPEG в base64 и его размеры в точках. */
export type Jpeg = { data: string; w: number; h: number };

/** JPEG не больше `side` точек по длинной стороне. 1600 точек хватает и чеку, и шильдику: 200–400 КБ. */
export function toJpeg(img: HTMLImageElement, side: number, quality = 0.82): Jpeg {
  const k = Math.min(1, side / Math.max(img.naturalWidth, img.naturalHeight));
  const [w, h] = [img.naturalWidth, img.naturalHeight].map((x) => Math.max(1, Math.round(x * k)));
  const el = document.createElement('canvas');
  el.width = w;
  el.height = h;
  const c = el.getContext('2d');
  if (!c) throw 'Снимок не обработался';
  // Прозрачное в JPEG стало бы чёрным.
  c.fillStyle = '#fff';
  c.fillRect(0, 0, w, h);
  c.imageSmoothingQuality = 'high';
  c.drawImage(img, 0, 0, w, h);
  return { data: base64(el.toDataURL('image/jpeg', quality)), w, h };
}

/** Снимки, уже уменьшенные: у каждого — по JPEG на каждую из сторон, о которых спросили. `bad` — сколько не открылось, `more` —
 * сколько выбрали сверх `most`. */
export type Picked = { shots: Jpeg[][]; bad: number; more: number };

/** Файлы — в JPEG. Не открылся один — остальные всё равно на месте. */
export async function toJpegs(files: File[], sides: number[], most = Infinity): Promise<Picked> {
  const out: Picked = { shots: [], bad: 0, more: Math.max(0, files.length - most) };
  for (const f of files.slice(0, most)) {
    const img = await openImage(f).catch(() => null);
    if (img) out.shots.push(sides.map((s) => toJpeg(img, s)));
    else out.bad++;
  }
  return out;
}

/**
 * Снимки из галереи или, с `camera`, прямо с камеры — не больше `most`, каждый уменьшен до каждой из `sides`. На Android их
 * читает сам Android: WebView отдаёт из галереи не всякий снимок и не знает HEIC (iPhone, часть телефонов Samsung). Отменили —
 * пусто.
 */
export async function pickPhotos({ camera = false, most = 1, sides }: { camera?: boolean; most?: number; sides: number[] }): Promise<Picked> {
  if (isAndroid) return call('pick', { camera, most, sides });
  return toJpegs(await pickFiles({ accept: 'image/*', capture: camera, multiple: most > 1 }), sides, most);
}

/** Лист: `wide` — на боку, `mono` — печатать одной чёрной краской. */
export type Paper = { size: 'A4' | 'A5'; wide: boolean; mono: boolean };

/**
 * Печать страницы: на бумагу уходит то, что оставляет `@media print`. На компьютере — окно печати браузера, на Android —
 * печать системы: лист уже выбран, а «Сохранить как PDF» — там же. Размер листа приложение задаёт ещё и в `@page`.
 */
export async function printPage(name: string, paper: Paper): Promise<void> {
  if (isAndroid) return call('print', { name, paper });
  window.print();
}
