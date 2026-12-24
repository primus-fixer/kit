// Контекстные меню приложений на kit: правая кнопка мыши (на телефоне — долгое нажатие там, где оно не выбирает)
// открывает меню со своими пунктами для того, на чём нажали. Меню браузера («Назад», «Обновить», «Печать») не
// показывается нигде, кроме полей ввода: там остаётся системное — с «Вырезать» и «Вставить».
//
// Меню на экране одно: `<ContextMenu />` ставится один раз, в корне приложения; открывает его `openMenu()`.
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Icon } from './icons';

/** Пункт меню; 'sep' — черта между группами пунктов. */
export type MenuItem =
  | {
      label: string;
      icon?: string;
      run: () => void;
      /** Удаление и другие необратимые — красным. */
      danger?: boolean;
      /** Сейчас недоступен (виден серым). */
      off?: boolean;
      /** Клавиша для того же действия — справа, подсказкой. */
      keys?: string;
      /** Выбор одного из нескольких: выбранный — с галочкой. */
      checked?: boolean;
      /** Жирным — варианты исправления слова, как в меню системы. */
      strong?: boolean;
    }
  | 'sep';

type Shown = { x: number; y: number; label: string; items: MenuItem[]; back: HTMLElement | null; keyboard: boolean };

/** Откуда пришло меню: координаты указателя, а с клавиатуры (клавиша «меню», Shift+F10) — элемент. */
export type MenuFrom = { clientX: number; clientY: number; currentTarget?: EventTarget | null; target?: EventTarget | null; preventDefault?: () => void; stopPropagation?: () => void };

let show: ((m: Shown) => void) | null = null;

/** Без черт в начале, в конце и двух подряд. */
function tidy(items: MenuItem[]): MenuItem[] {
  const out: MenuItem[] = [];
  for (const it of items) if (it !== 'sep' || (out.length > 0 && out[out.length - 1] !== 'sep')) out.push(it);
  while (out[out.length - 1] === 'sep') out.pop();
  return out;
}

/** Открыть меню у указателя (или под элементом, если его вызвали с клавиатуры). Меню браузера не появится. */
export function openMenu(e: MenuFrom, label: string, items: MenuItem[]) {
  e.preventDefault?.();
  e.stopPropagation?.();
  const list = tidy(items);
  if (!list.length || !show) return;
  let x = e.clientX;
  let y = e.clientY;
  const el = (e.currentTarget ?? e.target) as HTMLElement | null;
  const keyboard = x === 0 && y === 0 && !!el && typeof el.getBoundingClientRect === 'function';
  if (keyboard && el) {
    const r = el.getBoundingClientRect();
    x = r.left + Math.min(24, r.width / 2);
    y = r.bottom;
  }
  show({ x, y, label, items: list, back: document.activeElement as HTMLElement | null, keyboard });
}

/** Скопировать текст: буфер обмена, а где он недоступен — через скрытое поле. */
export function copy(text: string) {
  const fallback = () => {
    const t = document.createElement('textarea');
    t.value = text;
    t.setAttribute('readonly', '');
    t.style.cssText = 'position:fixed;top:-1000px;opacity:0';
    document.body.append(t);
    t.select();
    document.execCommand('copy');
    t.remove();
  };
  if (navigator.clipboard?.writeText) navigator.clipboard.writeText(text).catch(fallback);
  else fallback();
}

/** Пункты для ссылки и выделенного текста — общие для любого места. `open` — как приложение открывает ссылку. */
export function textItems(href: string | null, selected: string, open?: (href: string) => void): MenuItem[] {
  const items: MenuItem[] = [];
  if (href && /^https?:\/\//i.test(href)) {
    if (open) items.push({ label: 'Открыть ссылку в браузере', icon: 'external', run: () => open(href) });
    items.push({ label: 'Копировать адрес ссылки', icon: 'link', run: () => copy(href) });
  }
  if (selected.trim()) items.push('sep', { label: 'Копировать', icon: 'copy', keys: 'Ctrl+C', run: () => copy(selected) });
  return items;
}

/** Нажали в поле ввода — там своё меню системы (исправление слов, вставить). */
const editable = (t: Element | null) => !!t?.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"])');

/** Последнее касание — пальцем: долгое нажатие на телефоне выделяет текст, его меню не трогаем. */
let lastPointer = 'mouse';

/** Меню на экране — одно на всё приложение. `items` — пункты там, где своего меню нет (по умолчанию — ссылка и
 * выделенный текст, {@link textItems}). */
export function ContextMenu({ items: general = textItems }: { items?: (href: string | null, selected: string) => MenuItem[] }) {
  const [m, setM] = useState<Shown | null>(null);
  const [at, setAt] = useState<{ left: number; top: number } | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const make = useRef(general);
  make.current = general;

  useEffect(() => {
    show = (next) => {
      setAt(null);
      setM(next);
    };
    const pointer = (e: PointerEvent) => void (lastPointer = e.pointerType);
    // Всё, что не открыло своё меню: ссылка или выделенный текст — их пункты; остальное — без меню браузера.
    const any = (e: MouseEvent) => {
      if (e.defaultPrevented) return;
      const t = e.target instanceof Element ? e.target : null;
      const touch = ((e as PointerEvent).pointerType || lastPointer) === 'touch';
      if (touch || editable(t)) return;
      const href = t?.closest('a[href]')?.getAttribute('href') ?? null;
      openMenu(e, 'Действия', make.current(href, window.getSelection()?.toString() ?? ''));
    };
    document.addEventListener('pointerdown', pointer, true);
    document.addEventListener('contextmenu', any);
    return () => {
      show = null;
      document.removeEventListener('pointerdown', pointer, true);
      document.removeEventListener('contextmenu', any);
    };
  }, []);

  const close = (refocus: boolean) => {
    const back = m?.back;
    setM(null);
    if (refocus && back && document.contains(back)) back.focus({ preventScroll: true });
  };

  // В пределах окна: справа не помещается — левее указателя, снизу — выше. Открыли с клавиатуры — фокус на первом
  // пункте; мышью — фокус остаётся где был (в тексте — курсор), стрелка вниз переходит в меню.
  useLayoutEffect(() => {
    if (!m || !box.current) return;
    const r = box.current.getBoundingClientRect();
    const left = m.x + r.width > window.innerWidth - 8 ? Math.max(8, m.x - r.width) : m.x;
    const top = m.y + r.height > window.innerHeight - 8 ? Math.max(8, Math.min(m.y, window.innerHeight - 8) - r.height) : m.y;
    setAt({ left, top });
    if (m.keyboard) box.current.querySelector<HTMLElement>('[role^="menuitem"]:not(:disabled)')?.focus({ preventScroll: true });
  }, [m]);

  // Закрывается нажатием мимо, прокруткой, сменой размера окна и уходом из окна. Клавиши, пока меню открыто, —
  // его: стрелки ходят по пунктам, Enter и пробел выбирают, Esc и Tab закрывают; клавиши экрана не срабатывают.
  // Другая клавиша закрывает меню и делает своё (буква — в текст).
  useEffect(() => {
    if (!m) return;
    const outside = (e: Event) => !box.current?.contains(e.target as Node) && close(false);
    const away = () => close(false);
    const key = (e: KeyboardEvent) => {
      if (['Shift', 'Control', 'Alt', 'Meta'].includes(e.key)) return;
      const items = [...(box.current?.querySelectorAll<HTMLButtonElement>('[role^="menuitem"]:not(:disabled)') ?? [])];
      const at = items.indexOf(document.activeElement as HTMLButtonElement);
      const go = (i: number) => items[(i + items.length) % items.length]?.focus({ preventScroll: true });
      const mine = ['Escape', 'Tab', 'ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key) || ((e.key === 'Enter' || e.key === ' ') && at >= 0);
      if (!mine) return close(false);
      e.preventDefault();
      e.stopPropagation();
      if (e.key === 'Enter' || e.key === ' ') items[at].click();
      else if (e.key === 'Escape' || e.key === 'Tab') close(true);
      else if (e.key === 'ArrowDown') go(at + 1);
      else if (e.key === 'ArrowUp') go(at < 0 ? -1 : at - 1);
      else if (e.key === 'Home') go(0);
      else go(-1);
    };
    document.addEventListener('pointerdown', outside, true);
    document.addEventListener('scroll', outside, true);
    window.addEventListener('keydown', key, true);
    window.addEventListener('resize', away);
    window.addEventListener('blur', away);
    return () => {
      document.removeEventListener('pointerdown', outside, true);
      document.removeEventListener('scroll', outside, true);
      window.removeEventListener('keydown', key, true);
      window.removeEventListener('resize', away);
      window.removeEventListener('blur', away);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [m]);

  if (!m) return null;
  const pick = (it: Exclude<MenuItem, 'sep'>) => {
    if (it.off) return;
    close(true);
    it.run();
  };
  return (
    <div
      ref={box}
      className="menu ctx-menu"
      role="menu"
      aria-label={m.label}
      style={{ left: at?.left ?? m.x, top: at?.top ?? m.y, visibility: at ? 'visible' : 'hidden' }}
      onContextMenu={(e) => e.preventDefault()}
    >
      {m.items.map((it, i) =>
        it === 'sep' ? (
          <span key={i} className="ctx-sep" role="separator" />
        ) : (
          <button
            key={i}
            type="button"
            role={it.checked === undefined ? 'menuitem' : 'menuitemradio'}
            aria-checked={it.checked}
            tabIndex={-1}
            className={it.danger ? 'danger' : it.strong ? 'strong' : undefined}
            disabled={it.off}
            onClick={() => pick(it)}
          >
            {it.checked ? <Icon name="check" size={18} stroke={2.25} /> : it.icon ? <Icon name={it.icon} size={18} /> : <span className="ctx-pad" aria-hidden="true" />}
            <span className="ctx-label">{it.label}</span>
            {it.keys && <span className="ctx-keys">{it.keys}</span>}
          </button>
        ),
      )}
    </div>
  );
}
