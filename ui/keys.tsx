// Клавиши на компьютере и подсказка «Клавиши» — общие для приложений на kit.
import { useEffect, useRef } from 'react';
import { Icon } from './icons';

const inApp = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
const isMobileApp = inApp && /android|iphone|ipad/i.test(navigator.userAgent);

/**
 * Клавиша — по месту на клавиатуре (`KeyboardEvent.code`), а не по букве: в русской раскладке T — это «Е», и
 * действие срабатывает в любой раскладке. С Shift — «Shift+KeyU».
 */
export const keyOf = (e: KeyboardEvent): string => (e.shiftKey ? 'Shift+' : '') + e.code;

/** Печатают ли сейчас: поле, список, текст — тогда клавиши остаются полю. */
export const typing = (e: KeyboardEvent): boolean => {
  const t = e.target as HTMLElement | null;
  return !!t && (t.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(t.tagName));
};

/** Открыто ли поверх что-то своё (меню, окно) — Esc закрывает его, а не экран. */
export const overlayOpen = (): boolean => !!document.querySelector('.menu, .sheet-back');

/**
 * Клавиши экрана: `map` — клавиша → действие. Не срабатывают на телефоне, пока печатают и с Ctrl, Alt, Cmd (это
 * клавиши системы и программы). Действие, которое вернуло false, клавишу не забирает.
 */
export function useKeys(map: Record<string, (e: KeyboardEvent) => boolean | void>, on = true) {
  const ref = useRef(map);
  ref.current = map;
  useEffect(() => {
    if (!on || isMobileApp) return;
    const handle = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || e.repeat || typing(e)) return;
      const f = ref.current[keyOf(e)];
      if (!f) return;
      if (f(e) !== false) e.preventDefault();
    };
    window.addEventListener('keydown', handle);
    return () => window.removeEventListener('keydown', handle);
  }, [on]);
}

/** Клавиша для подсказки: варианты («←» или «J»), вариант — одна клавиша или сочетание (Shift + I). */
export type KeyHint = string[][];
export const keyHint = (...alts: string[]): KeyHint => alts.map((a) => (a === '+' ? ['+'] : a.split('+')));

/** Группа подсказок: клавиши и что они делают. */
export type KeyGroup = { title: string; note?: string; rows: [KeyHint, string][] };

/** «Клавиши»: что можно делать с клавиатуры на компьютере. Закрывается Esc, крестиком и нажатием мимо. */
export function KeysSheet({ groups, note = 'Клавиши работают и в русской раскладке: буква — по месту на клавиатуре.', onClose }: { groups: KeyGroup[]; note?: string; onClose: () => void }) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      onClose();
    };
    window.addEventListener('keydown', key, true);
    return () => window.removeEventListener('keydown', key, true);
  }, [onClose]);
  return (
    <div className="sheet-back" onClick={onClose}>
      <div className="sheet keys" role="dialog" aria-modal="true" aria-label="Клавиши" onClick={(e) => e.stopPropagation()}>
        <div className="sheet-head">
          <h2 className="sec">Клавиши</h2>
          <button type="button" className="icon-btn" aria-label="Закрыть" onClick={onClose}>
            <Icon name="x" />
          </button>
        </div>
        {note && <p className="small muted">{note}</p>}
        {groups.map((g) => (
          <section key={g.title} className="stack-s">
            <h3 className="label keys-title">{g.title}</h3>
            {g.note && <p className="small muted">{g.note}</p>}
            <dl className="keys-list">
              {g.rows.map(([alts, text]) => (
                <div key={text + alts.join()} className="keys-row">
                  <dt>
                    {alts.map((combo, i) => (
                      <span key={i}>
                        {i > 0 && <span className="muted"> или </span>}
                        {combo.map((k, j) => (
                          <span key={j}>
                            {j > 0 && ' + '}
                            <kbd>{k}</kbd>
                          </span>
                        ))}
                      </span>
                    ))}
                  </dt>
                  <dd>{text}</dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
      </div>
    </div>
  );
}
