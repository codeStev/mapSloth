#!/usr/bin/env bash
# Starts a Samba server for the network share tests (ADR-0117) on
# 127.0.0.1:4450, with a synthetic pack in the share "packs", for user
# "sloth". Needs `smbd` (package samba) and root. Prints the server's
# process id; then run the tests with MAPSLOTH_TEST_SMB=127.0.0.1:4450.
set -euo pipefail

packs="$(cd "$(dirname "$0")/.." && pwd)/scenarios/packs"
dir="$(mktemp -d)"
chmod 755 "$dir"
mkdir -p "$dir/share/deep/er" "$dir/state"
cp "$packs/synthetic.dungeondraft_pack" "$dir/share/deep/er/scenario pack.dungeondraft_pack"
chmod -R a+rX "$dir/share"

# The client's "sloth" is whoever runs this: no account to create.
echo "$(id -un) = sloth" > "$dir/users"
cat > "$dir/smb.conf" <<CONF
[global]
  server role = standalone server
  interfaces = 127.0.0.1
  bind interfaces only = yes
  smb ports = 4450
  disable netbios = yes
  load printers = no
  username map = $dir/users
  passdb backend = tdbsam:$dir/state/passdb.tdb
  private dir = $dir/state
  state directory = $dir/state
  cache directory = $dir/state
  lock directory = $dir/state
  pid directory = $dir/state
  ncalrpc dir = $dir/state/ncalrpc
  log file = $dir/log
[packs]
  path = $dir/share
  read only = yes
CONF

printf 'slow-secret\nslow-secret\n' | smbpasswd -c "$dir/smb.conf" -L -s -a "$(id -un)" > /dev/null
smbd -D -s "$dir/smb.conf"
for _ in $(seq 50); do
  if [ -s "$dir/state/smbd.pid" ] && (exec 3<> /dev/tcp/127.0.0.1/4450) 2> /dev/null; then
    cat "$dir/state/smbd.pid"
    exit 0
  fi
  sleep 0.2
done
echo "smbd didn't start:" >&2
tail "$dir/log" >&2
exit 1
