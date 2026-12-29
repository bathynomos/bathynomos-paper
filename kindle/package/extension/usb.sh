#!/bin/sh
# Has computers see the drive as they see that of a phone, so that it is never taken away
# from Paper, and then as the Kindle shows it again.
# Usage: usb.sh take|give <directory of what is running>

running=$2
usb=$running/usb
# How the maker had loaded the module that gives the whole drive to a computer.
drive=$running/mass-storage
settings=/sys/kernel/config
gadget=$settings/usb_gadget/bathynomos-paper
english=0x409

unmake() {
  umount "$usb/endpoints"
  [ -d "$gadget" ] || return 0
  # The kernel has mostly taken it from the controller as the program ended.
  [ -z "$(cat "$gadget/UDC")" ] || echo > "$gadget/UDC"
  rm "$gadget/configs/paper.1/ffs.paper"
  rmdir "$gadget/configs/paper.1" "$gadget/functions/ffs.paper" "$gadget/strings/$english" "$gadget"
}

make() {
  modprobe libcomposite && modprobe usb_f_fs || return
  mountpoint -q "$settings" || mount -t configfs none "$settings" || return
  mkdir "$gadget" && mkdir "$gadget/strings/$english" "$gadget/configs/paper.1" \
    "$gadget/functions/ffs.paper" || return
  # The numbers that Linux has for a gadget of this kind.
  echo 0x1d6b > "$gadget/idVendor"
  echo 0x0100 > "$gadget/idProduct"
  echo BathynomOS > "$gadget/strings/$english/manufacturer"
  echo "BathynomOS Paper" > "$gadget/strings/$english/product"
  cat /proc/usid > "$gadget/strings/$english/serialnumber"
  # In mA, for the battery.
  echo 500 > "$gadget/configs/paper.1/MaxPower"
  ln -s "$gadget/functions/ffs.paper" "$gadget/configs/paper.1/" || return
  mkdir -p "$usb/endpoints" && ln -sfn "$gadget" "$usb/gadget" || return
  mount -t functionfs paper "$usb/endpoints"
}

take() {
  # Only the interface of the maker knows whether the code of the reader was typed.
  [ -e /var/local/system/userpasswdenabled ] && return 1
  # The drive is not here if a computer has it.
  grep -q " /mnt/us " /proc/mounts || return
  module=/sys/module/g_mass_storage
  # A run that was cut short has not given it back.
  if [ -e "$drive" ]; then
    unmake
  else
    # The other models have what the maker made for them, which is left alone.
    [ -d "$module" ] || return
    for setting in "$module"/parameters/*; do
      value=$(cat "$setting")
      case $value in
        '' | '(null)') ;;
        *) echo "${setting##*/}=$value" || return ;;
      esac
    done > "$drive.new"
    mv "$drive.new" "$drive" || return
  fi
  if [ -d "$module" ]; then
    rmmod g_mass_storage || return
  fi
  make
}

give() {
  [ -e "$drive" ] || return 0
  unmake
  set --
  while IFS= read -r setting; do
    set -- "$@" "$setting"
  done < "$drive"
  modprobe g_mass_storage "$@" && rm "$drive"
}

case $1 in
  take)
    take && exit
    give
    exit 1
    ;;
  give) give ;;
esac
