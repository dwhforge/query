read -rsp 'OpenCode password: ' OPENCODE_PASSWORD
echo
export OPENCODE_PASSWORD

node scripts/run-opencode-dwhquery-web.mjs /tmp/dwhq-business-test
