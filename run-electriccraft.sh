#!/usr/bin/env bash
# Launch ElectricCraft from anywhere; optional argument: path to .ewb / .ecsch
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
exec "$DIR/dist/electriccraft" "$@"
