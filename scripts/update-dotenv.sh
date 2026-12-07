#!/bin/sh
set -eu

script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)

if [ "${1-}" = --help ] || [ "${1-}" = -h ]; then
	printf '%s\n' 'Usage: update-dotenv.sh [options]' \
		'Run every update-dotenv.*.sh in this checkout, in filename order.' \
		'Options are passed through to each updater.'
fi

status=0
for updater in "$script_dir"/update-dotenv.*.sh; do
	[ -f "$updater" ] || continue
	if [ -x "$updater" ]; then
		"$updater" "$@" || status=$?
	else
		sh "$updater" "$@" || status=$?
	fi
done
exit "$status"
