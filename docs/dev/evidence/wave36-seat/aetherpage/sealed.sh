#!/bin/bash
# sealed.sh <cmd...>: runs it where only loopback exists.
if [ -z "$SEALED" ]; then exec env -u HTTPS_PROXY -u HTTP_PROXY -u https_proxy -u http_proxy -u ALL_PROXY -u all_proxy SEALED=1 unshare -n "$0" "$@"; fi
python3 -c "import fcntl,socket,struct;fcntl.ioctl(socket.socket(),0x8914,struct.pack('16sH14s',b'lo',0x41,b''))"
exec "$@"
