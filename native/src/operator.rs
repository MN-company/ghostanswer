//! Public page contains no session data. Every account endpoint needs a bearer token.
use super::{App,ApiResult};
use axum::{Router,extract::State,response::{Html,IntoResponse,Response},routing::get,http::{StatusCode,header}};
use std::{sync::Arc,time::Instant};
use qrcode::{QrCode,render::svg};

pub async fn qr_svg(State(s):State<Arc<App>>)->ApiResult<Response>{
    let q=s.qr.lock().map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
    let (text,until)=q.as_ref().filter(|(_,t)|*t>Instant::now()).ok_or(StatusCode::NOT_FOUND)?;
    let _=until;
    let code=QrCode::new(text.as_bytes()).map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(([(header::CONTENT_TYPE,"image/svg+xml"),(header::CACHE_CONTROL,"no-store"),(header::CONTENT_SECURITY_POLICY,"default-src 'none'")],code.render::<svg::Color>().min_dimensions(320,320).build()).into_response())
}
async fn home()->Response {
    ([(header::CACHE_CONTROL,"no-store"),(header::CONTENT_SECURITY_POLICY,"default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src blob:; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"),(header::X_CONTENT_TYPE_OPTIONS,"nosniff"),(header::REFERRER_POLICY,"no-referrer")],Html(include_str!("../operator/index.html"))).into_response()
}
async fn script()->Response{ ([(header::CONTENT_TYPE,"application/javascript"),(header::CACHE_CONTROL,"no-store")],include_str!("../operator/operator.js")).into_response() }
async fn style()->Response{ ([(header::CONTENT_TYPE,"text/css"),(header::CACHE_CONTROL,"no-store")],include_str!("../operator/operator.css")).into_response() }
pub fn public_routes()->Router{Router::new().route("/",get(home)).route("/operator.js",get(script)).route("/operator.css",get(style)).route("/healthz",get(||async{"ok"}))
    .route("/healthz/ghost",get(crate::guardian::public_health)).route("/healthz/ghost/key",axum::routing::post(crate::guardian::outside::bark_key))
    // The old addresses: a dashboard deployed before this server still asks there.
    .route("/healthz/bea",get(crate::guardian::public_health)).route("/healthz/bea/key",axum::routing::post(crate::guardian::outside::bark_key))}

#[cfg(test)]
mod tests{
    use super::*;
    use tower::Service;
    #[tokio::test]
    async fn the_old_health_addresses_answer_like_the_new_ones(){
        let ask=|method:&'static str,path:&'static str|async move{
            let r=public_routes().call(axum::http::Request::builder().method(method).uri(path).body(axum::body::Body::empty()).unwrap()).await.unwrap();
            (r.status(),axum::body::to_bytes(r.into_body(),4096).await.unwrap())
        };
        let health=ask("GET","/healthz/ghost").await;
        assert!(serde_json::from_slice::<serde_json::Value>(&health.1).unwrap()["ok"].is_boolean());
        assert_eq!(health,ask("GET","/healthz/bea").await);
        for path in ["/healthz/ghost/key","/healthz/bea/key"]{assert_eq!(ask("POST",path).await.0,StatusCode::UNAUTHORIZED,"{path}");}
    }
}
