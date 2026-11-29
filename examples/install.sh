mkdir -p /tmp/dwhq-business-test

cd ..

cp examples/opencode-sales/*.csv /tmp/dwhq-business-test/

node scripts/install-opencode-dwhquery.mjs /tmp/dwhq-business-test
