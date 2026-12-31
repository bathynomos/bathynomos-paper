#!/usr/bin/env bash
# Checks under a real Upstart that Paper opens as the Kindle starts, and that the usual
# interface starts whatever becomes of Paper. The power is cut between two starts.
# Usage: check-startup.sh
set -euo pipefail

here=$(realpath "$(dirname "$0")")
image=bathynomos-paper-startup
kindle=
trap '[ -z "$kindle" ] || docker rm --force --volumes "$kindle" > /dev/null' EXIT

run() { docker exec "$kindle" "$@"; }
does() { run sh -c "echo '$1' > /mnt/us/does"; }
calls() { run grep --count --extended-regexp "$1" /mnt/us/calls || true; }
script() { run "/mnt/us/extensions/bathynomos-paper/startup/$1.sh" > /dev/null; }

fail() {
  echo "failed: $1"
  run cat /mnt/us/calls
  exit 1
}

# `until_true <what is expected> <command>`
until_true() {
  local what=$1
  shift
  for _ in $(seq 100); do
    "$@" && return
    sleep 0.1
  done
  fail "$what"
}

is_there() { run initctl status "$1" | grep --quiet start/running; }
# In place of the usual interface, which waits.
is_open() { run pgrep --full 'sleep 1000$' > /dev/null && ! is_there framework; }
is_over() { run initctl status bathynomos-paper | grep --quiet stop/waiting; }
has_read() { [ "$(calls '^read')" -eq "$1" ]; }
has_no_doubt() { ! run sh -c 'ls /var/local/bathynomos-paper-starts/*' > /dev/null 2>&1; }

nothing_is_frozen() {
  for name in awesome volumd; do
    [ "$(calls "killall -STOP $name")" -eq "$(calls "killall -CONT $name")" ] \
      || fail "$name is still frozen"
  done
}

# The usual interface has all that it needs.
is_given_back() {
  until_true "Paper is over" is_over
  for service in framework stored rcm; do
    until_true "$service is there" is_there "$service"
  done
  ! is_there scanner || fail "a service that is not used has started"
  nothing_is_frozen
}

turn_on() {
  docker start "$kindle" > /dev/null
  until_true "the Kindle starts" is_there x
}
# What was not written to the disk yet is kept, unlike on a Kindle.
cut_power() {
  docker kill "$kindle" > /dev/null
  turn_on
}
# `turn_off <what the Kindle does it by>`
turn_off() {
  run initctl "$@"
  until_true "Paper is over" is_over
  [ "$(calls '^ends Paper')" -eq 0 ] || fail "Paper leaves the screen before the windows do"
  sleep 1
  ! is_there framework || fail "the interface starts as the Kindle turns off"
  ! is_there rcm || fail "a service starts again as the Kindle turns off"
}

# `stays_closed <what it is if not>`
stays_closed() {
  sleep 1
  until_true "the start file is done" is_over
  has_read 0 || fail "$1"
  is_given_back
}

# A Kindle that has Paper on its drive, turned on. `new [where the drive is]`
new() {
  [ -z "$kindle" ] || docker rm --force --volumes "$kindle" > /dev/null
  kindle=$(docker run --detach --volume "${1:-/mnt/us}" --tmpfs /var/tmp "$image")
  until_true "the interface starts" is_there framework
  run mkdir -p /mnt/us/extensions/bathynomos-paper
  docker cp --quiet "$here/extension/." "$kindle:/mnt/us/extensions/bathynomos-paper"
  for program in bathynomos-paper-kindle bathynomos-reader-pdf certificates.pem; do
    run cp /usr/local/bin/program "/mnt/us/extensions/bathynomos-paper/$program"
  done
  run sh -c 'echo 80 > /mnt/us/battery; echo 0.1.0 > /mnt/us/extensions/bathynomos-paper/version'
}

docker build --quiet --tag "$image" "$here/test" > /dev/null

echo "It opens at each start, once it was asked to."
new
does "is used"
script install
[ "$(run grep mntroot /mnt/us/calls | xargs)" = "mntroot rw mntroot ro" ] \
  || fail "the system stays open"
for _ in 1 2 3; do
  cut_power
  until_true "Paper opens" is_open
done
has_no_doubt || fail "a good start is doubted"

echo "A new package replaces the programs, and leaves the system of the Kindle alone."
run truncate --size 0 /mnt/us/calls
script install
[ "$(calls mntroot)" -eq 0 ] || fail "the system was written again"

echo "The reader leaves: the usual interface is back, until the next start."
does "is left"
cut_power
until_true "Paper is run" has_read 1
is_given_back
run initctl restart lab126_gui > /dev/null
sleep 1
has_read 1 || fail "Paper opens again"

echo "The reader opens it again above the usual interface, which has its home back after."
script install
does "is left"
run sh -c ': > /mnt/us/calls'
run /mnt/us/extensions/bathynomos-paper/start.sh
until_true "Paper is run" has_read 1
is_given_back
[ "$(calls startdefault)" -eq 1 ] || fail "its home is not back"

echo "It fails after it was used: it opens again."
does "fails once used"
cut_power
until_true "Paper is run again" has_read 3

echo "It fails at two starts: the third is left to the usual interface."
does "fails at once"
script install
for _ in 1 2; do
  cut_power
  until_true "Paper is run" has_read 1
  is_given_back
done
cut_power
stays_closed "Paper opens after two failures"

echo "It shows nothing and the power is cut: the third start is left too."
does "shows nothing"
script install
for _ in 1 2; do
  cut_power
  until_true "Paper opens" is_open
done
cut_power
stays_closed "Paper opens after two failures"

echo "It was never touched and the Kindle is turned off: the sixth start is left."
script install
for start in 1 2 3 4 5; do
  cut_power
  until_true "Paper opens" is_open
  # The maker also starts its job by itself, as when the battery is empty.
  if [ "$start" -eq 1 ]; then
    turn_off start --no-wait shutdown SHUTDOWN_MODE=critical_battery > /dev/null
  else
    turn_off emit --no-wait runlevel RUNLEVEL=0
  fi
  nothing_is_frozen
done
cut_power
stays_closed "Paper opens after five starts without an answer"

echo "It does not see the windows go: it is ended, and the Kindle turns off."
does "ignores the windows"
script install
cut_power
until_true "Paper opens" is_open
run initctl emit --no-wait runlevel RUNLEVEL=0
until_true "Paper is over" is_over
! is_open || fail "Paper is still there"
! is_there framework || fail "the interface starts as the Kindle turns off"
does "is used"

echo "Its start is ended by hand: the usual interface is back."
script install
cut_power
until_true "Paper opens" is_open
run initctl stop bathynomos-paper > /dev/null
is_given_back

# `updated <what the version that is fetched does>`
updated() {
  does "updates"
  run sh -c "echo '$1' > /mnt/us/next; rm -rf /mnt/us/ran /var/local/bathynomos-paper-fetched"
  cut_power
}
# Whether Paper was run from these places, one after the other.
ran() { [ "$(run cat /mnt/us/ran | xargs)" = "$*" ]; }
copied=/var/local/bathynomos-paper
fetched=/var/local/bathynomos-paper-fetched/paper

echo "A version is fetched: it runs at once, and at the next start."
script install
updated "is used"
until_true "it opens" is_open
ran $copied $fetched || fail "another one was run"
cut_power
until_true "it opens" is_open
ran $copied $fetched $fetched || fail "another one was run"

echo "The version that is fetched fails: the one before is there at once, for good."
updated "fails at once"
until_true "the one before opens" is_open
ran $copied $fetched $copied || fail "another one was run"
[ "$(run cat /var/local/bathynomos-paper-fetched/failed)" = 9.9.9 ] || fail "nothing tells it"
cut_power
until_true "it opens" is_open
ran $copied $fetched $copied $copied || fail "another one was run"

echo "It fails and cannot be taken away: it is not run again."
run touch /mnt/us/stuck
updated "fails at once"
until_true "the copied one opens" is_open
ran $copied $fetched $copied || fail "another one was run"
run test -e $fetched || fail "it was taken away"
run rm /mnt/us/stuck

echo "What runs it is broken: the one before is there all the same."
updated "has a broken script"
until_true "the one before opens" is_open
ran $copied $copied || fail "another one was run"

echo "It is left without a touch: it is tried again, but not for ever."
updated "is left untouched"
places="$copied $fetched"
for _ in 2 3 4 5; do
  until_true "it is run" ran "$places"
  until_true "it is left" is_over
  # The start itself gives up sooner.
  run rm -rf /var/local/bathynomos-paper-starts
  cut_power
  places="$places $fetched"
done
until_true "it is run" ran "$places"
until_true "it is left" is_over
run rm -rf /var/local/bathynomos-paper-starts
does "is used"
cut_power
until_true "the one before opens" is_open
ran "$places" $copied || fail "another one was run"

echo "It shows nothing and the power is cut: the next start is that of the one before."
updated "shows nothing"
until_true "it is run" ran $copied $fetched
cut_power
until_true "the one before opens" is_open
ran $copied $fetched $copied || fail "another one was run"

echo "A version that was good comes back when the next one is not."
updated "is used"
until_true "it opens" is_open
run sh -c "echo updates > $fetched/does; echo 'fails at once' > /mnt/us/next"
cut_power
until_true "it is run" ran $copied $fetched $fetched $fetched $fetched
run test -e $fetched || fail "the one before is not back"

echo "What was fetched is removed on request."
run initctl stop bathynomos-paper > /dev/null
until_true "Paper is over" is_over
run sh /mnt/us/extensions/bathynomos-paper/forget.sh
[ -z "$(run ls -A /var/local/bathynomos-paper-fetched)" ] || fail "something is left"

echo "A package that a computer brings takes the place of what was fetched."
updated "is used"
until_true "it opens" is_open
run sh -c 'echo 0.2.0 > /mnt/us/extensions/bathynomos-paper/version'
cut_power
until_true "it opens" is_open
ran $copied $fetched $fetched || fail "another one was run"
run initctl stop bathynomos-paper > /dev/null
until_true "Paper is over" is_over
run rm /mnt/us/ran
script install
cut_power
until_true "it opens" is_open
ran $copied || fail "another one was run"
run initctl stop bathynomos-paper > /dev/null

echo "A computer wants the drive: Paper ends, gives it, and opens again once it is back."
does "sees a computer"
cut_power
until_true "it opens" is_open
has_read 3 || fail "it was run another number of times"
[ "$(calls '^gives the drive')" -eq 1 ] || fail "the drive was not given"
run initctl stop bathynomos-paper > /dev/null
is_given_back

echo "The drive does not come back: the usual interface does."
does "loses the drive"
script install
cut_power
until_true "Paper is run" has_read 2
is_given_back

does "is used"
script install
echo "The windows of the usual interface fail under Paper: its services wait for them."
does "is left"
cut_power
is_given_back
does "is used"
run sh -c '/mnt/us/extensions/bathynomos-paper/start.sh > /dev/null 2>&1 &'
until_true "Paper opens" run sh -c 'pgrep --full "sleep 1000$" > /dev/null'
run initctl stop x > /dev/null
until_true "a service is back" is_there rcm
! is_there stored || fail "a service has started without its windows"
nothing_is_frozen

echo "A file on the drive, or a code to type, leaves the start to the usual interface."
script install
run mkdir -p /var/local/system
for file in /mnt/us/paper-off.txt /var/local/system/userpasswdenabled; do
  run touch "$file"
  cut_power
  stays_closed "Paper opens in spite of $file"
  run rm "$file"
done

echo "A Wi-Fi that was kept off as the power went is given back, and holds nothing if it cannot."
run touch /mnt/us/paper-off /mnt/us/wifi-off /mnt/us/hangs
cut_power
stays_closed "Paper opens in spite of the file"
run test -e /mnt/us/wifi-off || fail "nothing hung"
run rm /mnt/us/hangs
cut_power
stays_closed "Paper opens in spite of the file"
until_true "the Wi-Fi is given back" run test ! -e /mnt/us/wifi-off
run rm /mnt/us/paper-off
run touch /mnt/us/wifi-off /mnt/us/hangs
does "is left"
cut_power
until_true "Paper is run" has_read 1
is_given_back
run rm /mnt/us/wifi-off /mnt/us/hangs

echo "The programs are gone: the usual interface starts."
script install
run rm -rf /var/local/bathynomos-paper
cut_power
stays_closed "Paper opens without its programs"

echo "There is no drive: the usual interface starts."
new /mnt/other
script install
cut_power
until_true "it is waited for" is_over
stays_closed "Paper opens without a drive"

echo "Nothing is written with an empty battery."
new
run sh -c 'echo 20 > /mnt/us/battery'
! script install || fail "it was installed"
! run test -e /var/local/bathynomos-paper || fail "the programs were copied"
[ "$(calls mntroot)" -eq 0 ] || fail "the system was opened"
run sh -c 'echo 80 > /mnt/us/battery'

echo "A system that cannot be closed again is told."
run sh -c 'echo ro > /mnt/us/refused'
! script install || fail "the installation says that all is well"
! script remove || fail "the removal says that all is well"
run rm /mnt/us/refused

echo "An end cut short closes the system all the same."
for task in install remove; do
  run sh -c 'rm -f /etc/upstart/bathynomos-paper.conf; : > /mnt/us/calls'
  [ "$task" = install ] || script install
  run touch /mnt/us/interrupts
  script "$task" || true
  run rm /mnt/us/interrupts
  [ "$(run grep mntroot /mnt/us/calls | tail -n 1)" = "mntroot ro" ] || fail "it stays open"
done

echo "Nothing is left once it is removed."
system() { run find /etc /var/local | sort; }
script remove
before=$(system)
script install
script remove
[ "$(system)" = "$before" ] || fail "something is left"
does "is used"
cut_power
sleep 1
has_read 0 || fail "Paper opens"

# As Paper does it, while it has the screen.
asked() {
  run env PAPER_OPEN=yes sh "/mnt/us/extensions/bathynomos-paper/$1.sh" > /dev/null
}

echo "The reader has Paper open no more, from Paper: it goes on until they leave."
script install
does "is used"
cut_power
until_true "Paper opens" is_open
run sh -c ': > /mnt/us/calls'
asked startup/remove
is_open || fail "Paper is closed"
run test -e /var/local/bathynomos-paper/start.sh || fail "its programs are gone under it"
[ "$(calls '^eips')" -eq 0 ] || fail "something is written over Paper"
cut_power
until_true "the interface starts" is_there framework
has_read 0 || fail "Paper opens"
does "is left"
run /mnt/us/extensions/bathynomos-paper/start.sh
until_true "Paper is run" has_read 1
run test ! -e /var/local/bathynomos-paper || fail "its programs stay"

echo "The reader has Paper open again, from Paper, unless something is in the way."
run sh -c 'echo 20 > /mnt/us/battery'
status=0
asked startup/install || status=$?
[ "$status" -eq 2 ] || fail "the battery is not told"
run sh -c 'echo 80 > /mnt/us/battery'
asked startup/install
does "is used"
cut_power
until_true "Paper opens" is_open

echo "The reader removes Paper, from Paper: the books alone stay."
run mkdir -p /mnt/us/books /mnt/us/documents /var/local/bathynomos-paper-fetched/paper
run touch /mnt/us/books/book.epub /mnt/us/documents/bathynomos-paper.sh
asked uninstall
left=$(run find /etc /var/local /mnt/us -name '*bathynomos-paper*')
[ -z "$left" ] || fail "this is left: $left"
run test -e /mnt/us/books/book.epub || fail "a book is gone"
cut_power
until_true "the interface starts" is_there framework
