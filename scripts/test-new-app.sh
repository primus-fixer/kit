#!/usr/bin/env bash
# Проверка заготовки нового приложения: из template/ создаётся приложение с kit из этой папки (а не с GitHub),
# и оно проходит свои проверки — ядро и мост (cargo test) и интерфейс (сборка с проверкой типов).
#
#   bash scripts/test-new-app.sh            # всё
#   bash scripts/test-new-app.sh --no-cargo # только создание и интерфейс
set -euo pipefail

KIT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
CARGO=1
[ "${1:-}" = "--no-cargo" ] && CARGO=0

# Пакет интерфейса kit — архивом, как его ставит npm с GitHub.
(cd "$KIT" && npm pack --silent --pack-destination "$WORK" > /dev/null)
TGZ="$(find "$WORK" -maxdepth 1 -name 'primus-fixer-kit-*.tgz' | head -n 1)"

python3 "$KIT/scripts/new-app.py" --id kitdemo --latin KitDemo --name "Пример" --acc "Пример" --gen "Примера" \
  --tag KDM --tcp 47590 --udp 47591 --desc "Пример приложения на kit" \
  --kit-rev 0000000 --kit-path "$KIT" --kit-npm "file:$TGZ" "$WORK/demo"

# Повторно в ту же папку — отказ: файлы уже есть.
if python3 "$KIT/scripts/new-app.py" --id kitdemo --latin KitDemo --name "Пример" --acc "Пример" --gen "Примера" \
  --tag KDM --tcp 47590 --udp 47591 --desc "Пример" --kit-rev 0000000 "$WORK/demo" 2> /dev/null; then
  echo "new-app перезаписал готовое приложение без --force" >&2
  exit 1
fi
# Занятые названия, порты и метки других приложений — отказ.
refuse() {
  local why="$1"
  shift
  if python3 "$KIT/scripts/new-app.py" "$@" --name "Другое" --acc "Другое" --gen "Другого" --desc "Другое" \
    --kit-rev 0000000 "$WORK/other" 2> /dev/null; then
    echo "new-app $why" >&2
    exit 1
  fi
}
refuse "взял метку «Полки»" --id other --latin Other --tag PLK --tcp 47592 --udp 47593
refuse "взял метку «Моста»" --id other --latin Other --tag MST --tcp 47592 --udp 47593
refuse "взял порт «Ящика»" --id other --latin Other --tag OTH --tcp 47520 --udp 47593
refuse "взял порт «Моста» 1.1.0" --id other --latin Other --tag OTH --tcp 47592 --udp 47801
refuse "создал «Полку» заново" --id polka --latin Polka --tag PLK --tcp 47510 --udp 47511
refuse "создал bridge — название «Моста» 1.1.0" --id bridge --latin Bridge --tag OTH --tcp 47592 --udp 47593
refuse "создал «Мост» с чужой меткой" --id most --latin Most --tag OTH --tcp 47810 --udp 47811
refuse "создал «Мост» с чужими портами" --id most --latin Most --tag MST --tcp 47592 --udp 47593
refuse "взял порт «Доски»" --id other --latin Other --tag OTH --tcp 47592 --udp 47531
refuse "создал «Доску» с чужой меткой" --id doska --latin Doska --tag OTH --tcp 47530 --udp 47531
[ ! -e "$WORK/other" ] || { echo "new-app начал писать файлы, хотя отказал" >&2; exit 1; }

# Приложение из списка занятых — только со своими меткой и портами.
python3 "$KIT/scripts/new-app.py" --id most --latin Most --name "Мост" --acc "Мост" --gen "Моста" \
  --tag MST --tcp 47810 --udp 47811 --desc "Мост" --kit-rev 0000000 "$WORK/most" > /dev/null
grep -q 'tcp_port: 47810' "$WORK/most/crates/most-core/src/lib.rs"
grep -q 'magic: \*b"MSTL"' "$WORK/most/crates/most-core/src/lib.rs"

grep -q 'kitdemo-db-key-v1' "$WORK/demo/app/src-tauri/src/names.rs"
grep -q 'name: "Пример", name_acc: "Пример", name_gen: "Примера", feminine: false' "$WORK/demo/crates/kitdemo-core/src/lib.rs"

(cd "$WORK/demo/app" && npm install --no-audit --no-fund --loglevel=error && npm run build)

if [ "$CARGO" = 1 ]; then
  # Библиотеки kit собраны и для его проверок: общая папка сборки.
  (cd "$WORK/demo" && CARGO_TARGET_DIR="$KIT/target/new-app" cargo test --workspace)
fi
echo "Заготовка: приложение создаётся и проходит свои проверки"
