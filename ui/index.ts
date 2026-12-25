// Интерфейс приложений на kit: тема, элементы экрана, меню и клавиши, своя полоса окна, экран входа, обмен,
// резервные копии, обновления.
// Стили — '@primus-fixer/kit/ui/styles.css', шрифты — '@primus-fixer/kit/ui/fonts'; правила — docs/design.md.
export { SCHEMES, applyTheme, type Scheme, type ThemeMode, type Tokens } from './theme';
export { store, stored } from './storage';
export { Icon, addIcons } from './icons';
export { Bar, Cut, Header, Row, Seg } from './elements';
export { ContextMenu, copy, openMenu, textItems, type MenuFrom, type MenuItem } from './menu';
export { KeysSheet, keyHint, keyOf, overlayOpen, typing, useKeys, type KeyGroup, type KeyHint } from './keys';
export { useAndroidBack } from './back';
export { imagesOf, openImage, pickFiles, pickPhotos, printPage, toJpeg, toJpegs, type Jpeg, type Paper, type Picked } from './media';
export { default as TitleBar, customTitleBar, setTitleBarColors } from './TitleBar';
export { LOCKED, LockScreen, PinFlow, bioLabel, isWindows, lockCommands, type LockApi, type LockNames, type LockStatus, type PinMode } from './lock';
export { WifiSection, agoText, wifiCommands, type LanCode, type LanEvent, type LanNearby, type LanPeer, type LanView, type PairResult, type WifiApi, type WifiWords } from './wifi';
export { CloudSection, cloudCommands, lastText, stepText, type CloudApi, type CloudEvent, type CloudLast, type CloudLogin, type CloudProviderView, type CloudStatus, type CloudStep, type CloudWords } from './cloud';
export {
  BackupSection,
  backupCommands,
  bytesText,
  countText,
  demoBackup,
  whenText,
  type BackupApi,
  type BackupCounts,
  type BackupEvery,
  type BackupInfo,
  type BackupLast,
  type BackupRestored,
  type BackupStatus,
  type BackupWords,
} from './backup';
export { UpdateNotice, UpdateSection, checkUpdate, installUpdate, startUpdates, updateCommands, useUpdate, type UpdateApi, type UpdateChecked, type UpdateFound, type UpdateProgress, type UpdateView } from './update';
