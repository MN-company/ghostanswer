# Keep it running

~~~sh
./ghostanswer status           # is it running, and where
./ghostanswer update           # newest version, same data
./ghostanswer logs             # follow the log
./ghostanswer link             # new first-login link, or resume a failed installation
./ghostanswer reset-password   # link to choose a new password
./ghostanswer sending off      # stop every message
~~~

## If something breaks

GhostAnswer restarts by itself after a crash or a reboot. Its internal guardian checks the live service every 30 seconds, restarts Ghost when a vital part stops and tells you once when a problem lasts, and once when it is solved: with a Bark notification on the iPhone or, without Bark, in your WhatsApp chat with yourself. Some things need you, such as scanning a new QR code. It never sends again a message whose outcome is unknown. If the whole machine stops, nothing on it can warn you.

If the address does not answer, check that the hostname points to your server, that ports 80 and 443 are open and that Docker is running, then look at `./ghostanswer logs`.

## Data and backups

Your data is in the Docker volume `selfhost_bea-state`. Never run `docker compose down -v`: it deletes it.

Keep a copy of `deploy/selfhost/.env` in a safe place. It holds the keys that open the service credentials and the backups.

Ghost makes verified local snapshots. For encrypted copies elsewhere, set `V12_BACKUP_S3_ENDPOINT`, `V12_BACKUP_S3_BUCKET`, `V12_BACKUP_S3_REGION`, `V12_BACKUP_S3_ACCESS_KEY` and `V12_BACKUP_S3_SECRET_KEY` in the same file, then run `./ghostanswer link` or `./ghostanswer update`.

## On a platform such as Railway

Build `deploy/selfhost/Dockerfile`, mount a volume at `/data/v12`, and set the variables that `./ghostanswer install` writes in `.env`. Serve `dashboard/` from an HTTPS address that forwards `/api/operator` and `/api/events` to the backend paths `/operator` and `/operator/events`, and `/api/v1` unchanged; put that address in `DASHBOARD_ORIGIN`. `./ghostanswer code setup` and `./ghostanswer code reset` print the codes for the first login and for a new password.
