#!/usr/bin/env bash
export WEBKIT_DISABLE_COMPOSITING_MODE=1 XDG_RUNTIME_DIR=/tmp/run PYTHONDONTWRITEBYTECODE=1
mkdir -p /tmp/run
chmod 700 /tmp/run
rpm -i --nodeps /pkg/a/*.rpm 2>&1 | head -3
dbus-run-session -- xvfb-run -a -e /tmp/xvfb.log -s '-screen 0 1280x1024x24 -nolisten tcp -noreset' python3 "$@" 2> /tmp/err.log
code=$?
if [ "$code" != 0 ]; then
  echo '--- errors of the test'
  tail -20 /tmp/err.log | grep -vE 'dbus|portal|SpiReg|^$'
  echo '--- the virtual screen'
  tail -8 /tmp/xvfb.log 2> /dev/null | cut -c1-300
  echo '--- end of the app log'
  tail -40 /tmp/app.log 2> /dev/null | cut -c1-300
fi
exit "$code"
