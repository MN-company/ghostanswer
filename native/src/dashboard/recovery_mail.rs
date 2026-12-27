//! "Password dimenticata" by email: a link for the one configured owner address.
//! The address never comes from the request and is never shown to the caller.
use super::*;
use std::{sync::Mutex,time::Duration};

// The link outlives the pause between two emails: whoever keeps pressing the button,
// the owner always has one that works in the mailbox.
const TTL_SECS:i64=20*60;
const PAUSE_SECS:i64=15*60;
const API:&str="https://api.resend.com/emails";

/// Links are kept in memory only: a restart simply asks for a new email.
struct Link{digest:String,expires:i64,epoch:String}
struct Links{live:Vec<Link>,next:i64}
static LINKS:Mutex<Links>=Mutex::new(Links::new());

impl Links{
    const fn new()->Self{Self{live:Vec::new(),next:0}}
    fn issue(&mut self,epoch:&str,at:i64)->Option<String>{
        self.live.retain(|l|l.expires>at&&l.epoch==epoch);
        if at<self.next&&!self.live.is_empty()||at<self.next-PAUSE_SECS+60{return None}
        let code=URL_SAFE_NO_PAD.encode(rand::random::<[u8;32]>());
        self.next=at+PAUSE_SECS;self.live.push(Link{digest:digest(&code),expires:at+TTL_SECS,epoch:epoch.into()});
        Some(code)
    }
    /// Resend said no: that link reached nobody, so another try is fine in a minute.
    fn refused(&mut self,code:&str){let d=digest(code);self.live.retain(|l|l.digest!=d)}
    /// The epoch changes with every new password, so older links die with it.
    fn grant(&self,code:&str,epoch:&str,at:i64)->Option<(String,i64)>{
        let d=digest(code);
        self.live.iter().find(|l|l.expires>at&&l.epoch==epoch&&bool::from(l.digest.as_bytes().ct_eq(d.as_bytes()))).map(|l|(d.clone(),l.expires))
    }
}
/// The address and the key the owner saved among the plugins.
fn config()->Option<(String,String)>{crate::credentials::pair("RESEND").ok()}
pub(super) fn configured()->bool{config().is_some()}
pub(super) fn grant(h:&HeaderMap,epoch:&str,at:i64)->Option<(String,i64)>{
    let code=crate::auth_headers::bearer(h).filter(|v|valid_cookie(v))?;
    LINKS.lock().ok()?.grant(code,epoch,at)
}
/// Plain text on purpose: nobody can rewrite the link to track clicks.
fn message(to:&str,origin:&str,code:&str)->Value{
    json!({"from":"GhostAnswer <onboarding@resend.dev>","to":[to],"subject":"Nuova password per GhostAnswer",
        "text":format!("Apri questo link e scegli la nuova password:\n\n{origin}/#reset={code}\n\nVale 20 minuti e una sola volta. Se non l'hai chiesto tu, ignora questa email: la password non cambia.")})
}
async fn send(api:&str,key:&str,body:&Value)->Result<()>{
    let http=reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).user_agent("ghostanswer").timeout(Duration::from_secs(15)).build()?;
    let r=http.post(api).bearer_auth(key).json(body).send().await.map_err(|_|anyhow::anyhow!("mail_unreachable"))?;
    let status=r.status();if status.is_success(){return Ok(())}
    // Resend uses 403 both for a wrong key and for an address it will not write to.
    let other_address=status==StatusCode::FORBIDDEN&&r.json::<Value>().await.is_ok_and(|v|v["name"]=="validation_error");
    anyhow::bail!("mail_http_{}{}",status.as_u16(),if other_address{"_address"}else{""})
}
/// Saving the connection sends one real email: only that proves both the key and the address.
pub(super) async fn verify(to:&str,key:&str)->Result<Value,&'static str>{verify_at(API,to,key).await}
async fn verify_at(api:&str,to:&str,key:&str)->Result<Value,&'static str>{
    let body=json!({"from":"GhostAnswer <onboarding@resend.dev>","to":[to],"subject":"GhostAnswer può scriverti",
        "text":"Tutto a posto: se dimentichi la password della dashboard, il link per sceglierne una nuova arriva qui."});
    match send(api,key,&body).await.map_err(|e|e.to_string()){
        Ok(())=>Ok(json!({"verified":true,"email_sent":true})),
        Err(e) if e=="mail_http_403_address"=>Err("Resend può scrivere solo all'indirizzo con cui hai creato l'account Resend. Usa quello."),
        Err(e) if matches!(e.as_str(),"mail_http_400"|"mail_http_401"|"mail_http_403")=>Err("Resend non accetta questa chiave. Creane una nuova e incollala per intero."),
        Err(_)=>Err("Resend non risponde. Riprova tra un minuto."),
    }
}
pub(super) async fn handle(account:Option<&OwnerAccount>,origin:&str)->Response{
    let (Some(acc),Some((to,key)))=(account,config())else{return response(StatusCode::UNPROCESSABLE_ENTITY,json!({"error":"Il recupero via email non è ancora configurato."}))};
    let code=LINKS.lock().ok().and_then(|mut l|l.issue(&acc.session_key,now()));
    let Some(code)=code else{return response(StatusCode::TOO_MANY_REQUESTS,json!({"error":"Hai già un link valido nella tua email: guarda anche nello spam. Se non c'è, riprova tra qualche minuto."}))};
    match send(API,&key,&message(&to,origin,&code)).await{
        Ok(())=>response(StatusCode::OK,json!({"ok":true,"minutes":TTL_SECS/60})),
        Err(e)=>{
            // After a timeout the email may still arrive: only a clear refusal cancels its link.
            if e.to_string().starts_with("mail_http_4"){if let Ok(mut l)=LINKS.lock(){l.refused(&code)}}
            eprintln!("recovery mail: {e}");response(StatusCode::BAD_GATEWAY,json!({"error":"Non riesco a mandare l'email. Riprova tra un minuto; se succede ancora, controlla Resend nella pagina Plugin."}))}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn a_link_expires_and_dies_with_the_password_it_replaces(){
        let mut l=Links::new();let code=l.issue("old",1000).unwrap();
        let (d,expires)=l.grant(&code,"old",1001).unwrap();
        assert_eq!((d,expires),(digest(&code),1000+TTL_SECS));
        assert!(l.grant(&code,"new",1001).is_none());
        assert!(l.grant(&code,"old",1000+TTL_SECS).is_none());
        assert!(l.grant(&"A".repeat(43),"old",1001).is_none());
    }
    #[test]
    fn strangers_cannot_flood_the_mailbox(){
        let mut l=Links::new();let first=l.issue("k",10_000).unwrap();
        for t in [10_001,10_060,10_000+PAUSE_SECS-1]{assert!(l.issue("k",t).is_none());}
        // The next one leaves while the previous link still works.
        assert!(l.issue("k",10_000+PAUSE_SECS).is_some());assert!(l.grant(&first,"k",10_000+PAUSE_SECS).is_some());
    }
    #[test]
    fn a_refused_email_leaves_no_link_and_can_be_retried(){
        let mut l=Links::new();let code=l.issue("k",10_000).unwrap();l.refused(&code);
        assert!(l.grant(&code,"k",10_001).is_none());
        assert!(l.issue("k",10_059).is_none());assert!(l.issue("k",10_060).is_some());
    }
    #[test]
    fn a_link_works_once(){
        let st=Store::open(std::path::Path::new(":memory:")).unwrap();
        let a=make_account("1234").unwrap();assert!(st.save_owner_account(&a,None).unwrap());
        let at=now();let mut l=Links::new();let code=l.issue(&a.session_key,at).unwrap();
        let (d,expires)=l.grant(&code,&a.session_key,at).unwrap();
        let b=make_account("5678").unwrap();
        assert!(st.recover_owner_account(&b,&a.session_key,&d,expires).unwrap());
        assert!(l.grant(&code,&b.session_key,at).is_none());
        assert!(!st.recover_owner_account(&a,&b.session_key,&d,expires).unwrap_or(false));
    }
    #[tokio::test]
    async fn the_email_carries_the_link_and_a_refusal_is_an_error(){
        use axum::{Router,routing::post,Json};
        let app=Router::new().route("/ok",post(|h:HeaderMap,Json(v):Json<Value>|async move{
            assert_eq!(h["authorization"],"Bearer fixture");assert_eq!(v["to"][0],"owner@example.test");assert!(v.get("html").is_none());
            assert!(v["text"].as_str().unwrap().contains("https://ghost.example.test/#reset=CODE\n"));Json(json!({"id":"x"}))
        })).route("/no",post(||async{StatusCode::FORBIDDEN}))
            .route("/address",post(||async{(StatusCode::FORBIDDEN,Json(json!({"name":"validation_error"})))})).route("/test",post(||async{Json(json!({"id":"x"}))}));
        let l=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let base=format!("http://{}",l.local_addr().unwrap());
        tokio::spawn(async move{axum::serve(l,app).await.unwrap()});
        let m=message("owner@example.test","https://ghost.example.test","CODE");
        send(&format!("{base}/ok"),"fixture",&m).await.unwrap();
        assert_eq!(send(&format!("{base}/no"),"fixture",&m).await.unwrap_err().to_string(),"mail_http_403");
        assert_eq!(verify_at(&format!("{base}/test"),"owner@example.test","re_fixture").await.unwrap()["verified"],true);
        assert!(verify_at(&format!("{base}/no"),"owner@example.test","re_fixture").await.unwrap_err().contains("chiave"));
        assert!(verify_at(&format!("{base}/address"),"owner@example.test","re_fixture").await.unwrap_err().contains("indirizzo"));
    }
}
