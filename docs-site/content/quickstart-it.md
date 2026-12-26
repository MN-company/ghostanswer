# Installare Bea

Servono Docker con Compose v2, Python 3.10 o successivo, Git e le porte 80 e 443 libere. Funziona su Linux e macOS.

~~~sh
git clone https://github.com/MN-company/whatsapp-copilot.git
cd whatsapp-copilot
./bea install
~~~

## 1. Scegli l'indirizzo

- **Solo questo computer:** premi Invio. Bea sarà su `https://localhost`. Il browser avvisa sul certificato, perché è stato creato sul tuo computer: vai avanti.
- **Un server:** scrivi un nome, per esempio `bea.example.com`, il cui DNS punta già al server. Il certificato HTTPS è automatico. Scegli questa strada se vuoi Bea sul telefono.

L'installatore scarica un'immagine già pronta. Se per la tua versione non c'è, la compila, e può servire più di mezz'ora.

## 2. Apri il link

Alla fine compare un link privato, valido un'ora. Aprilo e scegli una password. Se è scaduto, usa `./bea link`.

## 3. Collega WhatsApp

La prima pagina dice che WhatsApp non è connesso: scegli **Collega WhatsApp**, poi **Genera QR**. Sul telefono apri WhatsApp, Dispositivi collegati, Collega un dispositivo, e inquadra il codice.

## 4. Aggiungi l'AI

Nella pagina **Plugin**, sotto **Chiavi dei servizi**, incolla una chiave [OpenRouter](https://openrouter.ai/settings/keys). Basta per risposte, foto, vocali e memoria. Aggiungi anche una chiave Gemini se vuoi le chiamate, che usano la voce dal vivo di Gemini.

## 5. Permetti gli invii

All'inizio Bea legge e prepara soltanto. Quando vuoi:

~~~sh
./bea sending on
~~~

Da quel momento scrive solo nelle chat che autorizzi dalla dashboard.

## Comandi utili

- `./bea status` dice se Bea risponde e dove.
- `./bea update` installa l'ultima versione e tiene i tuoi dati.
- `./bea reset-password` stampa un link per scegliere una nuova password.
- `./bea sending off` ferma gli invii.
