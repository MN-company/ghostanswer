# Tenerlo in funzione

~~~sh
./ghostanswer status           # se è acceso, e dove
./ghostanswer update           # ultima versione, stessi dati
./ghostanswer logs             # segue il registro
./ghostanswer link             # nuovo link di primo accesso, o riprende un'installazione interrotta
./ghostanswer reset-password   # link per scegliere una nuova password
./ghostanswer sending off      # ferma ogni messaggio
~~~

## Se qualcosa si rompe

GhostAnswer riparte da solo dopo un blocco o un riavvio. Il suo guardiano interno controlla il servizio ogni 30 secondi, riavvia Ghost quando si ferma una parte vitale e ti avvisa una volta quando un problema dura e una volta quando è risolto: con una notifica Bark sull'iPhone o, senza Bark, nella chat WhatsApp con te stesso. Per alcune cose servi tu, come inquadrare un nuovo codice QR. Un messaggio di cui non si conosce l'esito non viene mai rimandato. Se si ferma tutto il computer, da lì niente può avvisarti.

Se l'indirizzo non risponde, controlla che il nome punti al tuo server, che le porte 80 e 443 siano aperte e che Docker sia acceso, poi guarda `./ghostanswer logs`.

## Dati e copie

I tuoi dati sono nel volume Docker `selfhost_bea-state`. Non eseguire mai `docker compose down -v`: lo cancella.

Tieni una copia di `deploy/selfhost/.env` in un posto sicuro. Contiene le chiavi che aprono le credenziali dei servizi e le copie.

Ghost fa copie locali verificate. Per avere copie cifrate altrove, imposta `V12_BACKUP_S3_ENDPOINT`, `V12_BACKUP_S3_BUCKET`, `V12_BACKUP_S3_REGION`, `V12_BACKUP_S3_ACCESS_KEY` e `V12_BACKUP_S3_SECRET_KEY` nello stesso file, poi esegui `./ghostanswer link` o `./ghostanswer update`.

## Su una piattaforma come Railway

Costruisci `deploy/selfhost/Dockerfile`, monta un volume su `/data/v12` e imposta le variabili che `./ghostanswer install` scrive in `.env`. Servi `dashboard/` da un indirizzo HTTPS che inoltra `/api/operator` e `/api/events` ai percorsi `/operator` e `/operator/events` del server, e lascia uguale `/api/v1`; metti quell'indirizzo in `DASHBOARD_ORIGIN`. `./ghostanswer code setup` e `./ghostanswer code reset` stampano i codici per il primo accesso e per una nuova password.
