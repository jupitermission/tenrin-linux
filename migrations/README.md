# migrations

`<unix-timestamp>-<slug>.sh`, run in order by `tenrin update` after a snapshot. Idempotent, run as the user, never touch the user's own `custom` files. Never edit a migration after it ships. A brand-new user has them all recorded as done by `tenrin-setup-user`, so a migration only meets users set up before it shipped. Tested by `tests/migration-test.sh`.
