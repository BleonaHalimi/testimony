# A travel agency's booking admin, built on the halogen admin panel: 81 test files, JSON and form
# requests and payments, all on web routes. It has no `api` routes, so nothing is recorded: it's
# here to show the recorder breaks none of its tests. On Laravel Rust 0.5 and MySQL. See
# ../run.sh for what each setting is for.
#
# It needs a MySQL server. MYSQL_URL names one, without the database, such as
# mysql://root@127.0.0.1:3307; the `smarttt` database is made on it.

REPOSITORY="https://github.com/chengkangzai/smarttt-demo"
# The commit Testimony was first tried on, 25 December 2026.
REVISION="3775dc5b87fcf0d85a90a370ef60d7899d25bf14"

setup() {
    local url="${MYSQL_URL:-mysql://root@127.0.0.1:3306}"
    sed -e "s|^DATABASE_URL=.*|DATABASE_URL=$url/smarttt|" .env.example >.env
    mysql_command "$url" -e "CREATE DATABASE IF NOT EXISTS smarttt"
}

# Run the mysql client against the server in a mysql:// URL.
mysql_command() {
    local url="$1"
    shift
    local rest="${url#mysql://}"
    local credentials="${rest%@*}" address="${rest#*@}"
    local user="${credentials%%:*}" password=""
    [[ "$credentials" == *:* ]] && password="${credentials#*:}"
    mysql -u"$user" ${password:+-p"$password"} -h"${address%:*}" -P"${address#*:}" "$@"
}

WEB_ONLY=1
# Building its 81 test binaries at once runs out of memory on an 8 GB machine.
TEST_COMMAND="cargo test -j 2"

SECRETS=()
