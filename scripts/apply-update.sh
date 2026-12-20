set -eu
for i in {1..150}; do
  if ! kill -0 "$DP_PARENT" 2>/dev/null; then break; fi
  sleep .2
done
if kill -0 "$DP_PARENT" 2>/dev/null; then exit 1; fi
old="$DP_NEXT/previous.app"
mv "$DP_TARGET" "$old"
if ! mv "$DP_NEXT/DevPilot.app" "$DP_TARGET"; then
  mv "$old" "$DP_TARGET"
  open "$DP_TARGET"
  exit 1
fi
if ! open "$DP_TARGET"; then
  mv "$DP_TARGET" "$DP_NEXT/DevPilot.app"
  mv "$old" "$DP_TARGET"
  open "$DP_TARGET"
  exit 1
fi
