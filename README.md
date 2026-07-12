so you want to chat with people on your network without setting up a matrix server, making a discord bot, or paying slack for the privilege.

that's tug. it's a single binary you drop on any machine and it just works.

```
tug — Tiny User Group chat
```

one file. zero dependencies. 700 kilobytes. the whole thing — server, api, database, chat ui — lives in one rust binary that you can compile anywhere or just download and run.

## the quick version

grab the binary, run it, open your browser.

```bash
./tug
```

opens on `localhost:8080`. that's it. you're chatting.

want people on your network to join? bind to lan:

```bash
./tug -a 0.0.0.0 -p 9090
```

tell your friends to open `http://<your-ip>:9090` in their browser. they pick a name and they're in. no signups, no accounts, no bs.

## how it actually works

there's two servers running when you start tug:

- the **frontend** — binds wherever you tell it. serves the chat page and forwards api calls.
- the **api backend** — always on localhost, one port up. does all the real work.

the frontend proxies every `/api/*` request to the backend and injects the real client ip so the backend knows who's who. users never talk to the api directly.

all data — usernames, messages, bans — lives in one file called `tug_db.json` in whatever directory you run the binary from. it gets created on first run. it's just json. you can open it in any text editor and see exactly what's in there.

## flags

```
tug [OPTIONS]

OPTIONS:
    -a <ADDR>     bind address (default: localhost)
    -p <PORT>     port number (default: 8080)
    -b <IP>       ban an ip, then exit
    -u <IP>       unban an ip, then exit
    -h            show help
    -V            show version
```

the `help`, `-h`, and `--help` all do the same thing. same with `-V` and `--version`. pick whichever you remember.

some examples:

```bash
tug                              # localhost:8080
tug -a 0.0.0.0 -p 9090          # lan on port 9090
tug -a 192.168.1.50 -p 3000     # specific ip
tug -b 10.0.0.99                 # ban 10.0.0.99
tug -u 10.0.0.99                 # unban them
```

## the chat

dark theme. clean. each person gets a color based on their name so you can tell who's talking without reading the username every time. messages show relative timestamps — "3m ago", "just now" — and you can hover to see the exact time.

there's a light mode if you're into that. click the moon icon.

desktop notifications work if you click the bell and allow it in your browser. no sound, no beeping, just a quiet notification that someone said something.

you can export the entire chat as a json file with one click. the button's in the top right.

## what i built this with

rust. nothing else. the json parser, the http server, the database layer, the reverse proxy — all of it is std library only. no serde, no tokio, no actix-web, no hyper. the whole dependency list is empty. it compiles to one static binary with no runtime dependencies.

i did this partly because it's fun and partly because it means you can literally `scp` this one file to a raspberry pi or a vps or whatever and it'll run.

## the tech stuff

for anyone who cares about the internals:

| module | what it does |
|--------|-------------|
| `json.rs` | full rfc 8259 json parser, recursive descent, pretty printing |
| `http.rs` | http/1.1 server on raw tcp, one thread per connection |
| `db.rs` | reads and writes tug_db.json, atomic saves via tmp+rename |
| `api.rs` | 10 rest endpoints — users, messages, bans, stats |
| `frontend.rs` | the chat ui, embedded as a string in the binary |
| `main.rs` | cli parsing, two servers, reverse proxy between them |

the source has full doc comments on everything. run `cargo doc` if you want the generated html docs.

## the api

these exist but they're internal — the frontend proxies to them. here they are in case you want to curl around:

```
GET    /api/whoami             your ip, username, ban status
GET    /api/users              everyone who's registered
POST   /api/users/register     set your name: {"username": "alice"}
GET    /api/messages           all messages
GET    /api/messages?after=N   only messages after id N
POST   /api/messages           send a message: {"text": "yo"}
GET    /api/bans               list of banned ips
POST   /api/bans               ban an ip: {"ip": "10.0.0.99"}
DELETE /api/bans/<ip>          unban
GET    /api/stats              counts
POST   /api/clear              wipe all messages
```

## building from source

you need rust. that's it.

```bash
git clone <repo>
cd tug
cargo build --release
# binary is at target/release/tug
```

## ban stuff

bans are not in the chat ui. they're a server operator thing only. use the `-b` flag:

```bash
./tug -b 192.168.1.100
```

that writes to the database and exits. the running server picks up the change. banned users see a "you've been banned" screen when they try to load the chat. unban with `-u`.

## license

do whatever you want with it.