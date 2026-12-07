#!/bin/sh
set -eu

usage() {
	cat <<'HELP'
Usage: update-dotenv.op.sh [options]

Read one 1Password field and create or update a dotenv file. The existing
assignment is replaced automatically. The field value is never printed.

  --item NAME                 1Password item name or ID (default PlayFab)
  --section NAME              Item section (default Secret Keys)
                              Pass an empty name to search all sections.
  --field NAME                Item field label (default Default Key)
  --vault NAME                Limit an item lookup to this vault
  --reference op://...        Read a full 1Password secret reference instead
                              of using --item, --section, --field, or --vault
  --account ACCOUNT           Select a configured 1Password account
  --variable NAME             Dotenv variable (default CROSSWINDS_PLAYFAB_SECRET_KEY)
  --title-id ID               Also set CROSSWINDS_PLAYFAB_TITLE_ID
  --output-file PATH          Default is .env at this checkout's root.
                              Relative paths resolve from your current directory.
  -h, --help                  Show this help

Requires op and jq on PATH. Each invocation uses one 1Password request.
HELP
}

fail() {
	printf '%s\n' "$*" >&2
	exit 1
}

item=PlayFab
section='Secret Keys'
field='Default Key'
variable=CROSSWINDS_PLAYFAB_SECRET_KEY
reference=''
vault=''
account=''
title=''
output=''
item_lookup_options=false

while [ "$#" -gt 0 ]; do
	option=${1%%=*}
	case "$option" in
	-h | --help)
		usage; exit 0
		;;
	--item | --section | --field | --vault | --reference | --account | --variable | --title-id | --output-file)
		case "$1" in
		*=*) value=${1#*=} ;;
		*)
			[ "$#" -gt 1 ] || fail "$option needs a value."
			value=$2
			shift
			;;
		esac
		;;
	*) fail "Unknown option: $option. See --help." ;;
	esac
	case "$option" in
	--item)
		item=$value
		item_lookup_options=true
		;;
	--section)
		section=$value
		item_lookup_options=true
		;;
	--field)
		field=$value
		item_lookup_options=true
		;;
	--vault)
		vault=$value
		item_lookup_options=true
		;;
	--reference)
		[ -n "$value" ] || fail '--reference needs a nonempty value.'
		reference=$value
		;;
	--account) account=$value ;;
	--variable) variable=$value ;;
	--title-id) title=$value ;;
	--output-file)
		[ -n "$value" ] || fail '--output-file needs a nonempty path.'
		output=$value
		;;
	esac
	shift
done

case "$variable" in
'' | [0-9]* | *[!A-Za-z0-9_]*) fail 'The dotenv variable must be a valid environment variable name.' ;;
esac
case "$title" in
*[!A-Za-z0-9]*) fail 'The PlayFab title ID must be alphanumeric.' ;;
esac
[ "${#title}" -le 16 ] || fail 'The PlayFab title ID is too long.'
if [ -n "$title" ] && [ "$variable" = CROSSWINDS_PLAYFAB_TITLE_ID ]; then
	fail 'Choose a different --variable when also using --title-id.'
fi
if [ -n "$reference" ]; then
	case "$reference" in
	op://?*) ;;
	*) fail 'A 1Password secret reference must start with op://.' ;;
	esac
	[ "$item_lookup_options" = false ] || fail 'Use --reference by itself for the field lookup.'
else
	[ -n "$item" ] && [ -n "$field" ] || fail 'The item name and field label must be nonempty.'
fi

for required in op jq; do
	command -v "$required" >/dev/null 2>&1 || fail "$required was not found on PATH."
done

if [ -z "$output" ]; then
	root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd -P)
	output=$root/.env
elif command -v cygpath >/dev/null 2>&1; then
	output=$(cygpath -a -u -- "$output")
else
	case "$output" in
	/*) ;;
	*) output=$PWD/$output ;;
	esac
fi
if [ -e "$output" ] && [ ! -f "$output" ]; then
	fail 'The output path must be a regular file.'
fi

set +x
set --
if [ -n "$account" ]; then
	set -- --account "$account"
fi
if [ -n "$reference" ]; then
	set -- "$@" read --no-newline "$reference"
	secret=$(OP_DEBUG=false op "$@" && printf '.') || fail 'Could not read the 1Password secret reference.'
else
	set -- "$@" item get --format json --reveal
	if [ -n "$vault" ]; then
		set -- "$@" --vault "$vault"
	fi
	reply=$(OP_DEBUG=false op "$@" -- "$item") || fail 'Could not read the 1Password item.'
	secret=$(
		printf '%s' "$reply" | jq -er -j --arg section "$section" --arg field "$field" '
			[.sections[]? | select(.label == $section) | .id] as $sections
			| [.fields[]? | select(.label == $field)
				| select($section == "" or (.section.id as $id | $sections | index($id) != null))
				| .value]
			| if length == 1 and (.[0] | type == "string" and (contains("\u0000") | not))
				then .[0] + "." else empty end
		' 2>/dev/null
	) || fail 'Expected exactly one matching 1Password field. Check the item, section, and field.'
	unset reply
fi
# The marker keeps command substitution from dropping a secret's trailing newlines.
secret=${secret%.}
[ -n "$secret" ] || fail 'The 1Password field is empty.'

encoded=$(
	printf '%s' "$secret" | jq -Rsej '
		if test("\\A[A-Za-z0-9_./:=+-]+\\z") then .
		elif contains("\u0000") or contains("\r") then empty
		else reduce explode[] as $char ("\"";
			. + (if $char == 10 then "\\n"
				elif $char == 34 or $char == 36 or $char == 92 then "\\" + ([$char] | implode)
				else [$char] | implode end)) + "\""
		end
	' 2>/dev/null
) || fail 'The 1Password field could not be represented in a dotenv assignment.'
unset secret

umask 077
mkdir -p -- "$(dirname -- "$output")"
temporary=$(mktemp "$output.tmp.XXXXXXXX")
trap 'rm -f -- "$temporary"' EXIT
trap 'exit 1' HUP INT TERM
if [ -f "$output" ]; then
	awk -v key="$variable" -v title="$title" '
		function open_quote(text, quote, i, char) {
			for (i = 1; i <= length(text); i++) {
				char = substr(text, i, 1)
				if (char == "\\" && quote != "\047") i++
				else if (quote != "" && char == quote) quote = ""
				else if (quote == "" && (char == "\"" || char == "\047")) quote = char
				else if (quote == "" && char == "#" && (i == 1 || substr(text, i - 1, 1) ~ /[[:space:]]/)) break
			}
			return quote
		}
		{
			sub(/\r$/, "")
			if (quote != "") {
				quote = open_quote($0, quote)
				if (!replace) print
				next
			}
			replace = ($0 ~ "^[[:space:]]*(export[[:space:]]+)?" key "[[:space:]]*=" ||
				(title != "" && $0 ~ "^[[:space:]]*(export[[:space:]]+)?CROSSWINDS_PLAYFAB_TITLE_ID[[:space:]]*="))
			if ($0 ~ /^[[:space:]]*(export[[:space:]]+)?[A-Za-z_][A-Za-z0-9_]*[[:space:]]*=/) {
				value = $0
				sub(/^[^=]*=[[:space:]]*/, "", value)
				quote = open_quote(value, "")
			}
			if (!replace) print
		}
		END { if (quote != "") exit 1 }
	' "$output" >"$temporary" || fail 'Could not read the output file as dotenv.'
fi
printf '%s=%s\n' "$variable" "$encoded" >>"$temporary"
if [ -n "$title" ]; then
	printf 'CROSSWINDS_PLAYFAB_TITLE_ID=%s\n' "$title" >>"$temporary"
fi
mv -f -- "$temporary" "$output"
printf 'Updated %s in %s.\n' "$variable" "$output"
