CREATE ROLE crosswinds LOGIN PASSWORD 'crosswinds-local';
CREATE ROLE crosswinds_test LOGIN PASSWORD 'crosswinds-test-local';

CREATE DATABASE crosswinds OWNER crosswinds TEMPLATE template0;
-- Clone the clean development database before it can acquire any development data.
CREATE DATABASE crosswinds_test OWNER crosswinds_test TEMPLATE crosswinds;

REVOKE CONNECT ON DATABASE crosswinds FROM PUBLIC;
REVOKE CONNECT ON DATABASE crosswinds_test FROM PUBLIC;
GRANT CONNECT ON DATABASE crosswinds TO crosswinds;
GRANT CONNECT ON DATABASE crosswinds_test TO crosswinds_test;
