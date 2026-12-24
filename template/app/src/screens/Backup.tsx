// Резервная копия — общий раздел из kit; здесь — слова приложения и счётчики копии (src-tauri/src/backup.rs).
import { BackupSection as Section, countText, type BackupWords } from '@primus-fixer/kit/ui';
import { api, inApp, message } from '../api';
import { FEMININE, NAME } from '../ui';

const WORDS: BackupWords = {
  name: NAME,
  feminine: FEMININE,
  ext: '__ID__',
  what: 'Все записи и настройки',
  phone: 'Записи телефона попадают',
  counts: (c) => (c.records ? [countText(c.records, ['запись', 'записи', 'записей'])] : []),
};

/** Настройки → «Резервная копия»: пароль копий, папка, автокопии, восстановление из файла. */
export default function BackupSection({ toast, onRestored }: { toast: (text: string) => void; onRestored: () => void }) {
  return <Section api={api} words={WORDS} message={message} toast={toast} onRestored={onRestored} demo={!inApp} />;
}
