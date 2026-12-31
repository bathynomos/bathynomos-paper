#!/usr/bin/env bash
# Checks that a package starts, and that the Kindle gets back all that it lent, whatever
# becomes of the application. The commands of its system only write that they were called.
# Usage: check.sh <file of package.sh>
set -euo pipefail

file=$(realpath "$1")
work=$(mktemp --directory)
trap 'rm --recursive --force "$work"' EXIT

unzip -q "$file" -d "$work/us"
extension="$work/us/extensions/bathynomos-paper"
qemu-arm-static "$extension/bathynomos-paper-kindle" --version
python3 -m json.tool "$extension/menu.json" > "$work/menu.json"

mkdir "$work/commands"
for command in killall lipc-set-prop restart sleep stop; do
  printf '#!/bin/sh\necho "%s $*" >> "%s/calls"\n' "$command" "$work" > "$work/commands/$command"
done
# The Kindle is held upside down.
cat > "$work/commands/lipc-get-prop" << END
#!/bin/sh
echo "lipc-get-prop \$*" >> "$work/calls"
[ "\$*" != "com.lab126.winmgr orientation" ] || echo D
END
# It tells whether the Wi-Fi is kept off, and takes what it is to be.
cat > "$work/commands/lipc-hash-prop" << END
#!/bin/sh
if [ "\$1" = -n ]; then
  cat "$work/kept-off"
else
  echo "\$* \$(cat)" >> "$work/calls"
fi
END
echo 'wifi = (0)' > "$work/kept-off"
# All its jobs run, but the one that turns it off.
cat > "$work/commands/initctl" << END
#!/bin/sh
case "\$1 \$2" in
  "start --no-wait") echo "start \$3" >> "$work/calls" ;;
  "status shutdown") ;;
  status*) echo "\$2 start/running" ;;
esac
END
mv "$extension/bathynomos-paper-kindle" "$work/program"

calls() { grep --count --line-regexp "$1" "$work/calls" || true; }
# What is given back on its own may come after the end.
comes() {
  for _ in $(seq 50); do
    [ "$(calls "$1")" -ne 1 ] || return 0
    sleep 0.1
  done
  return 1
}

# The application becomes this, and the status of the script is to be 0 or not.
launch() {
  cat > "$extension/bathynomos-paper-kindle" << END
#!/bin/sh
echo "read \$*" >> "$work/calls"
[ "\$PAPER_HELD" = D ] || exit 1
$1
END
  chmod +x "$work/commands/"* "$extension/bathynomos-paper-kindle"
  : > "$work/calls"
  local status=0
  PATH="$work/commands:$PATH" "$extension/start.sh" || status=$?
  [ "$((status != 0))" -eq "$2" ]
  [ "$(calls 'stop .*')" -gt 0 ]
  [ "$(calls 'stop .*')" -eq "$(calls 'start .*')" ]
  for frozen in awesome volumd; do
    [ "$(calls "killall -STOP $frozen")" -eq 1 ]
    grep "killall .*$frozen" "$work/calls" | tail --lines 1 | grep --quiet -- -CONT
  done
  [ "$(calls "read --kept $extension/kept --package $extension --programs /var/local/bathynomos-paper-fetched $work/us/books")" -eq 1 ]
  [ "$(grep --invert-match 'com.lab126.cmd' "$work/calls" | tail --lines 1)" = "lipc-set-prop com.lab126.appmgrd startdefault 0" ]
}

# The reader leaves. The Wi-Fi is told once and for all to ask nothing of Amazon.
launch 'exit 0' 0
[ "$(calls 'restart wifid')" -eq 1 ] && [ -e "$work/us/WIFI_NO_NET_PROBE" ]
[ "$(calls 'lipc-set-prop com.lab126.cmd .*')" -eq 0 ]
# The system ends it, once the reader turned the Wi-Fi off.
echo 'wifi = (1)' > "$work/kept-off"
launch 'kill -9 $$' 1
comes 'lipc-set-prop com.lab126.cmd wirelessEnable 0'
comes 'com.lab126.cmd disableInterfaces { wifi = (0) }'
[ "$(calls 'restart wifid')" -eq 0 ]
# It is chosen again while it starts or runs.
launch "\"$extension/start.sh\"" 0
# The last run was cut short, and left its mark.
mkdir /var/tmp/bathynomos-paper
echo 0 > /var/tmp/bathynomos-paper/pid
launch 'exit 0' 0
# Nothing here is the screen of a Kindle.
launch "exec qemu-arm-static \"$work/program\" \"\$@\"" 1
grep --quiet "cannot take the screen" "$extension/log.txt"
