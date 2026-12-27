# Install GhostAnswer

You need Docker with Compose v2, Python 3.10 or later, Git, and free ports 80 and 443. Linux and macOS both work.

~~~sh
git clone https://github.com/MN-company/whatsapp-copilot.git
cd whatsapp-copilot
./ghostanswer install
~~~

The installer and the dashboard still show the earlier name, Bea. It is the same program, and `./bea` runs the same commands.

## 1. Choose the address

- **Only this computer:** press Enter. GhostAnswer will be at `https://localhost`. The browser warns about the certificate, because it was made on your computer: go on.
- **A server:** type a hostname, such as `ghost.example.com`, whose DNS already points to the server. The HTTPS certificate is automatic. Use this if you want Ghost on your phone.

The installer downloads a ready-made image. If there is none for your version, it compiles one, which can take more than half an hour.

## 2. Open the link

The installer prints a private link that works for one hour. Open it and choose a password. If it expired, run `./ghostanswer link`.

## 3. Connect WhatsApp

The first page says that WhatsApp is not connected: choose **Collega WhatsApp**, then **Genera QR**. On your phone open WhatsApp, Linked devices, Link a device, and scan the code.

## 4. Add AI

In the **Plugin** page, under **Chiavi dei servizi**, paste an [OpenRouter](https://openrouter.ai/settings/keys) key. It covers replies, photos, voice notes and memory. Add a Gemini key too if you want calls, which use Gemini's live voice.

## 5. Let it send

Ghost starts by reading and preparing only. When you are ready:

~~~sh
./ghostanswer sending on
~~~

It then sends only in the chats you allow in the dashboard. See [how it works](/docs/how-it-works/).
