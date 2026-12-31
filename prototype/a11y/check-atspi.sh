# Runs inside dbus-run-session with DISPLAY set: starts the a11y bus, turns it on (as a screen reader
# would), then checks each given shell build. Usage: bash a11y/check-atspi.sh <exe> [<exe> ...]
set -u
/usr/libexec/at-spi-bus-launcher --launch-immediately & bus=$!
sleep 2
gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus \
  --method org.freedesktop.DBus.Properties.Set org.a11y.Status IsEnabled '<true>' >/dev/null
fail=0
for exe in "$@"; do
  echo "== $exe"
  for run in "p7 --snow flakes" "p4 --pose hold"; do
    "$exe" --piece $run & p=$!
    sleep 3
    /usr/bin/python3 a11y/check-atspi.py ${run%% *} || fail=1
    kill $p; wait $p 2>/dev/null
  done
done
kill $bus
exit $fail
