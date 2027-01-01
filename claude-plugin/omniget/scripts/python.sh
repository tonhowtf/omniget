#!/usr/bin/env bash
for name in python3 python py; do
  if "$name" -c 'import sys; sys.exit(sys.version_info < (3, 9))' </dev/null >/dev/null 2>&1; then
    exec "$name" "$@"
  fi
done
echo "OmniGet plugin: Python 3.9 or newer was not found." >&2
exit 127
