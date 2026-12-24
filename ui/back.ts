// Системная кнопка «Назад» на Android. Пока есть что закрыть (окно, вложенный экран), приложение забирает её себе;
// нечего — слушателя нет, и «Назад» сворачивает приложение, как обычно.
import { useEffect, useRef } from 'react';

const isMobileApp = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window && /android|iphone|ipad/i.test(navigator.userAgent);

/** `on` — есть ли сейчас шаг назад внутри приложения. Права окна — `core:app:allow-register-listener` и
 * `core:app:allow-remove-listener` (в заготовке уже есть). */
export function useAndroidBack(handler: () => void, on = true) {
  const ref = useRef(handler);
  ref.current = handler;
  useEffect(() => {
    if (!isMobileApp || !on) return;
    let listener: { unregister(): Promise<void> } | null = null;
    let gone = false;
    import('@tauri-apps/api/app')
      .then(({ onBackButtonPress }) => onBackButtonPress(() => ref.current()))
      .then((l) => {
        if (gone) l.unregister().catch(() => undefined);
        else listener = l;
      })
      .catch(() => undefined);
    return () => {
      gone = true;
      listener?.unregister().catch(() => undefined);
    };
  }, [on]);
}
