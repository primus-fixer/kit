// Снимки и печать — общие для приложений на kit: выбор, уменьшение до JPEG, печать страницы.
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

const read = (file: Blob): Promise<string> =>
  new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result));
    r.onerror = () => reject('Файл не прочитался');
    r.readAsDataURL(file);
  });

/** Больше этого читать незачем: дальше снимок всё равно уменьшают. */
const MOST = 4096;

/** Открывает снимок. Чего WebView не умеет (HEIC с iPhone и части телефонов Samsung), на телефоне читает Android. */
export async function openImage(file: Blob): Promise<HTMLImageElement> {
  const url = URL.createObjectURL(file);
  try {
    return await load(url);
  } catch {
    if (isAndroid) {
      const jpeg = await call<{ data: string }>('jpeg', { data: base64(await read(file)), side: MOST }).catch(() => null);
      if (jpeg) return load(`data:image/jpeg;base64,${jpeg.data}`);
    }
    throw 'Снимок не открылся: подходят JPEG, PNG и WebP';
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** JPEG в base64, не больше `side` точек по длинной стороне. 1600 точек хватает и чеку, и шильдику: 200–400 КБ. */
export function toJpeg(img: HTMLImageElement, side: number, quality = 0.82): { data: string; w: number; h: number } {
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
