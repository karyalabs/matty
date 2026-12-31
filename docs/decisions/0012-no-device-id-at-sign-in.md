# 0012: Signing in sends no device id

**Decision.** `POST users/login` leaves `device_id` out, and
`users/login/desktop_token` sends it empty.

**Why it looks wrong.** The field is in the API, an id for the computer would
make the server's list of sessions easier to read, and older servers take any
value.

**Why it is so.** To Mattermost it is a push address, `<platform>:<token>`. From
12.0 a server refuses to sign in anybody who sends something else there. Only the
phone app has such a token.

**What keeps it so.** The comment on `Credentials::device_id` in
`crates/matty-api/src/endpoints/users.rs`, and the live suite against 12.0.
