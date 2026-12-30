//! Native calendar transports. No credentials in responses/logs; no event writes here.
use crate::{App,store::Store};
use diesel::{RunQueryDsl,sql_query,QueryableByName,Connection,SqliteConnection,sql_types::Text};
use anyhow::{Result,Context,ensure,bail};
use axum::{Router,extract::{State,Query},response::{IntoResponse,Response},routing::get,http::{StatusCode,header}};
use base64::{Engine as _,engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime,Utc,NaiveDate,NaiveDateTime,TimeZone,Datelike,Duration as CD};
use serde::Deserialize;
use serde_json::{Value,json};
use sha2::{Sha256,Digest};
use std::{collections::{BTreeMap,HashSet},sync::Arc,path::PathBuf,time::{Duration,Instant},fs};
use tokio::sync::Mutex;
use reqwest::{Client,Url,Method};
const DAV:&str="DAV:";
const CAL:&str="urn:ietf:params:xml:ns:caldav";
const SCOPE:&str="https://www.googleapis.com/auth/calendar.events.freebusy";
/// Google's consent page lets the owner grant only one of the two.
const MAIL_SCOPE:&str="https://www.googleapis.com/auth/gmail.readonly";
fn granted(v:&Value,scope:&str)->bool{v["scope"].as_str().unwrap_or("").split_whitespace().any(|s|s==scope)}
/// Something was granted and nothing beyond what was asked.
fn valid_grant(v:&Value)->bool{let s=v["scope"].as_str().unwrap_or("");!s.trim().is_empty()&&s.split_whitespace().all(|s|s==SCOPE||s==MAIL_SCOPE)}
const MAX:usize=262144;
pub fn handles(n:&str)->bool{matches!(n,"icloud_calendar_discover"|"icloud_calendar_probe"|"icloud_calendar_status"|"google_calendar_status"|"google_calendar_connect"|"google_calendar_disconnect")}
pub fn plan_read(n:&str)->bool{matches!(n,"icloud_calendar_status"|"google_calendar_status")}
struct Pending{hash:[u8;32],verifier:String,expires:Instant,redirect:String,generation:u64,credential_revision:i64,client_id:String}
#[derive(Default)]struct OAuth{pending:Option<Pending>,generation:u64}
#[derive(Default)]struct Apple{collections:BTreeMap<String,String>,names:BTreeMap<String,String>,last_probe:Option<(Instant,Vec<String>,Value)>}
pub struct Calendar{root:PathBuf,store:Arc<Store>,http:Client,apple:Mutex<Apple>,oauth:Mutex<OAuth>,pub(crate) unread:crate::gmail::Unread,agenda:Mutex<Option<(Instant,(i64,Option<u64>,chrono_tz::Tz),Value)>>,shown:Mutex<BTreeMap<String,String>>}
impl Calendar{
    pub fn new(root:PathBuf,store:Arc<Store>)->Result<Self>{Ok(Self{root,store,http:Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(3)).timeout(Duration::from_secs(7)).build()?,apple:Mutex::new(Apple::default()),oauth:Mutex::new(OAuth::default()),unread:Default::default(),agenda:Default::default(),shown:Default::default()})}
    pub(crate) fn http(&self)->&Client{&self.http}
    fn tokenfile(&self)->PathBuf{self.root.join("google-calendar-oauth.json")}
}
pub(crate) async fn limited(mut r:reqwest::Response,max:usize)->Result<Vec<u8>>{
    if let Some(n)=r.content_length(){ensure!(n<=max as u64,"response limit");}
    let mut b=Vec::new();while let Some(chunk)=r.chunk().await?{ensure!(b.len()+chunk.len()<=max,"response limit");b.extend_from_slice(&chunk);}Ok(b)
}
fn safe_apple(base:&Url,href:&str)->Result<Url>{
    ensure!(href.len()<=1024,"Apple URL length");let u=base.join(href)?;
    let host=u.host_str().context("missing host")?;
    let valid=host=="caldav.icloud.com"||host.strip_suffix("-caldav.icloud.com").and_then(|h|h.strip_prefix('p')).is_some_and(|p|!p.is_empty()&&p.bytes().all(|b|b.is_ascii_digit()));
    ensure!(valid&&u.scheme()=="https"&&u.username().is_empty()&&u.password().is_none()&&u.port_or_known_default()==Some(443)&&u.query().is_none()&&u.fragment().is_none(),"unexpected Apple location");Ok(u)
}
fn apple_credentials()->Result<(String,String)>{let (u,p)=crate::credentials::pair("ICLOUD_CALENDAR")?;ensure!(!u.is_empty()&&!p.is_empty(),"credentials missing");Ok((u,p))}
fn auto_discover()->bool{crate::config::allowed("ICLOUD_CALENDAR_AUTO_DISCOVER")||crate::credentials::dashboard_managed("ICLOUD_CALENDAR")}
fn xml(body:&str)->Result<roxmltree::Document<'_>>{ensure!(body.len()<=MAX&&!body.contains('\0')&&!body.to_ascii_uppercase().contains("<!DOCTYPE")&&!body.to_ascii_uppercase().contains("<!ENTITY"),"unsafe XML");Ok(roxmltree::Document::parse(body)?)}
fn tag(n:roxmltree::Node<'_, '_>,ns:&str,name:&str)->bool{n.is_element()&&n.tag_name().namespace()==Some(ns)&&n.tag_name().name()==name}
fn child<'a,'b>(n:roxmltree::Node<'a,'b>,ns:&str,name:&str)->Option<roxmltree::Node<'a,'b>>{n.children().find(|x|tag(*x,ns,name))}
fn good(n:roxmltree::Node<'_, '_>)->bool{child(n,DAV,"status").and_then(|v|v.text()).is_some_and(|t|t.split_whitespace().nth(1)==Some("200"))}
fn rows<'a,'b>(doc:&'a roxmltree::Document<'b>)->Result<Vec<roxmltree::Node<'a,'b>>>{
    let root=doc.root_element();ensure!(tag(root,DAV,"multistatus"),"invalid response");
    let r=root.children().filter(|n|tag(*n,DAV,"response")).collect::<Vec<_>>();ensure!(r.len()<=100,"response limit");Ok(r)
}
fn props<'a,'b>(n:roxmltree::Node<'a,'b>)->Vec<roxmltree::Node<'a,'b>>{n.children().filter(|x|tag(*x,DAV,"propstat")&&good(*x)).filter_map(|x|child(x,DAV,"prop")).flat_map(|x|x.children().filter(|x|x.is_element())).collect()}
fn property_href(body:&str,ns:&str,name:&str)->Result<String>{let doc=xml(body)?;let mut set=HashSet::new();for r in rows(&doc)?{for p in props(r){if tag(p,ns,name){if let Some(h)=child(p,DAV,"href").and_then(|n|n.text()){set.insert(h.to_owned());}}}}ensure!(set.len()==1,"ambiguous Apple property");Ok(set.into_iter().next().unwrap())}
async fn propfind(c:&Calendar,u:&str,p:&str,mut url:Url,depth:u8,fields:&str)->Result<(Url,String)>{
    let body=format!("<d:propfind xmlns:d=\"DAV:\" xmlns:c=\"{CAL}\"><d:prop>{fields}</d:prop></d:propfind>");
    for _ in 0..4{
        url=safe_apple(&url,url.as_str())?;
        let r=c.http.request(Method::from_bytes(b"PROPFIND")?,url.clone()).basic_auth(u,Some(p)).header("Depth",depth.to_string()).header("Content-Type","application/xml").body(body.clone()).send().await?;
        if matches!(r.status().as_u16(),301|302|307|308){url=safe_apple(&url,r.headers().get(header::LOCATION).context("missing redirect")?.to_str()?)?;continue}
        ensure!(r.status().as_u16()==207,"Apple discovery unavailable");
        return Ok((url,String::from_utf8(limited(r,MAX).await?)?))
    }bail!("redirect limit")
}
async fn discover(c:&Calendar)->Result<Vec<Value>>{
    let (u,p)=apple_credentials()?;discover_with(c,&u,&p).await
}
async fn discover_with(c:&Calendar,u:&str,p:&str)->Result<Vec<Value>>{
    let start=Url::parse("https://caldav.icloud.com/")?;
    let (b,r)=propfind(c,&u,&p,start,0,"<d:current-user-principal/>").await?;
    let principal=safe_apple(&b,&property_href(&r,DAV,"current-user-principal")?)?;
    let (b,r)=propfind(c,&u,&p,principal,0,"<c:calendar-home-set/>").await?;
    let home=safe_apple(&b,&property_href(&r,CAL,"calendar-home-set")?)?;
    let (b,r)=propfind(c,&u,&p,home,1,"<d:resourcetype/><d:displayname/><c:supported-calendar-component-set/>").await?;
    let doc=xml(&r)?;let mut found=BTreeMap::new();
    for row in rows(&doc)?{
        let ps=props(row);if !ps.iter().any(|x|tag(*x,DAV,"resourcetype")&&child(*x,CAL,"calendar").is_some()){continue}
        if ps.iter().find(|x|tag(**x,CAL,"supported-calendar-component-set")).is_some_and(|x|!x.children().any(|c|tag(c,CAL,"comp")&&c.attribute("name")==Some("VEVENT"))){continue}
        let href=child(row,DAV,"href").and_then(|x|x.text()).context("calendar href missing")?;
        let mut url=safe_apple(&b,href)?;if !url.path().ends_with('/'){let path=format!("{}/",url.path());url.set_path(&path);}
        let url=url.to_string();let alias=format!("cal_{}",&format!("{:x}",Sha256::digest(url.as_bytes()))[..12]);
        let name=ps.iter().find(|x|tag(**x,DAV,"displayname")).and_then(|x|x.text()).unwrap_or("").chars().take(120).collect::<String>();
        found.insert(alias.clone(),json!({"alias":alias,"display_name":name,"collection_url":url}));
    }Ok(found.into_values().collect())
}
// Owner-selected aliases persist; only Apple discovery supplies collection URLs.
#[derive(Clone,serde::Serialize,Deserialize)]
struct AppleSelection{revision:u64,credential_revision:i64,aliases:Vec<String>}
#[derive(QueryableByName)]struct AppleSelectionRow{#[diesel(sql_type=Text)]body:String}
pub fn init(c:&mut SqliteConnection)->Result<()>{sql_query("CREATE TABLE IF NOT EXISTS v18_apple_selection(id INTEGER PRIMARY KEY CHECK(id=1), body TEXT NOT NULL)").execute(c)?;sql_query("CREATE TABLE IF NOT EXISTS v18_google_consent(id INTEGER PRIMARY KEY CHECK(id=1), body TEXT NOT NULL)").execute(c)?;Ok(())}
fn validate_aliases(ids:&[String])->Result<()>{
    ensure!((1..=5).contains(&ids.len()),"select 1 to 5 calendars");
    let mut seen=HashSet::new();
    for a in ids{ensure!(a.len()==16&&a.starts_with("cal_")&&a.as_bytes()[4..].iter().all(|b|b.is_ascii_digit()||matches!(*b,b'a'..=b'f'))&&seen.insert(a),"invalid or duplicate calendar alias");}
    Ok(())
}
fn decode_selection(row:AppleSelectionRow)->Result<AppleSelection>{
    ensure!(row.body.len()<=4096,"invalid calendar selection");
    let s:AppleSelection=serde_json::from_str(&row.body)?;
    ensure!(s.revision>0&&s.credential_revision>0,"invalid calendar selection");validate_aliases(&s.aliases)?;Ok(s)
}
fn selection_db_read(c:&mut SqliteConnection)->Result<Option<AppleSelection>>{
    sql_query("SELECT body FROM v18_apple_selection WHERE id=1").load::<AppleSelectionRow>(c)?.pop().map(decode_selection).transpose()
}
fn selection_read(c:&Calendar)->Result<Option<AppleSelection>>{
    let mut conn=c.store.read()?;selection_db_read(&mut conn)
}
fn selection_write(c:&Calendar,s:&AppleSelection,expected:u64,owner:&crate::dashboard::OwnerSession<'_>)->Result<()>{
    let mut conn=c.store.0.lock()?;
    conn.transaction::<_,anyhow::Error,_>(|conn|{
        owner.require(conn)?;
        ensure!(selection_db_read(conn)?.map(|s|s.revision).unwrap_or(0)==expected,"calendar selection changed");
        sql_query("INSERT INTO v18_apple_selection(id,body) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET body=excluded.body").bind::<Text,_>(serde_json::to_string(s)?).execute(conn)?;
        Ok(())
    })
}
fn select_discovered(rows:&[Value],aliases:&[String])->Result<(BTreeMap<String,String>,BTreeMap<String,String>)>{
    validate_aliases(aliases)?;
    let mut urls=BTreeMap::new();let mut names=BTreeMap::new();let mut seen=HashSet::new();
    for alias in aliases{
        let mut matches=rows.iter().filter(|r|r["alias"].as_str()==Some(alias.as_str()));
        let r=matches.next().context("calendar not discovered")?;ensure!(matches.next().is_none(),"ambiguous calendar alias");
        let raw=r["collection_url"].as_str().context("missing collection")?;
        let url=safe_apple(&Url::parse("https://caldav.icloud.com/")?,raw)?;
        ensure!(url.path()!="/"&&url.path().ends_with('/')&&seen.insert(url.clone()),"invalid collection");
        urls.insert(alias.clone(),url.to_string());names.insert(alias.clone(),r["display_name"].as_str().unwrap_or("").to_owned());
    }
    Ok((urls,names))
}
async fn refresh_apple(c:&Calendar,a:&mut Apple)->Result<()>{
    let saved=selection_read(c)?;let revision=crate::credentials::revision("ICLOUD_CALENDAR");
    if let Some(s)=&saved{ensure!(s.credential_revision==revision&&crate::credentials::dashboard_managed("ICLOUD_CALENDAR"),"calendar selection must be confirmed again");}
    else{ensure!(!crate::credentials::dashboard_managed("ICLOUD_CALENDAR")&&auto_discover(),"explicit calendar selection required");}
    let rows=tokio::time::timeout(Duration::from_secs(20),discover(c)).await??;
    ensure!(crate::credentials::revision("ICLOUD_CALENDAR")==revision,"calendar credentials changed");
    let aliases=if let Some(s)=saved{s.aliases}else{rows.iter().filter_map(|r|r["alias"].as_str().map(str::to_owned)).collect()};
    let (urls,names)=select_discovered(&rows,&aliases)?;a.collections=urls;a.names=names;a.last_probe=None;Ok(())
}
pub async fn dashboard_selection_list(c:&Calendar)->Result<Value>{
    let a=c.apple.lock().await;let revision=crate::credentials::revision("ICLOUD_CALENDAR");
    ensure!(revision>0&&crate::credentials::dashboard_managed("ICLOUD_CALENDAR"),"configure iCloud credentials in Connections first");
    let saved=selection_read(c)?;
    let rows=tokio::time::timeout(Duration::from_secs(20),discover(c)).await??;
    ensure!(crate::credentials::revision("ICLOUD_CALENDAR")==revision,"calendar credentials changed");
    let selected=saved.as_ref().map(|s|s.aliases.clone()).unwrap_or_else(||collections(c,&a).unwrap_or_default().into_keys().collect());
    Ok(json!({"calendars":rows.iter().map(|r|json!({"alias":r["alias"],"display_name":r["display_name"]})).collect::<Vec<_>>(),"selected":selected,"revision":saved.as_ref().map(|s|s.revision).unwrap_or(0),"credential_revision":revision,"reconfirmation_required":saved.as_ref().is_some_and(|s|s.credential_revision!=revision),"events_read":false}))
}
pub async fn dashboard_selection_save(c:&Calendar,v:&Value,owner:&crate::dashboard::OwnerSession<'_>)->Result<Value>{
    ensure!(v["confirmed"]==true,"calendar selection confirmation required");
    let aliases:Vec<String>=serde_json::from_value(v["aliases"].clone())?;validate_aliases(&aliases)?;
    let mut a=c.apple.lock().await;let revision=crate::credentials::revision("ICLOUD_CALENDAR");
    ensure!(revision>0&&crate::credentials::dashboard_managed("ICLOUD_CALENDAR")&&v["credential_revision"].as_i64()==Some(revision),"calendar credentials changed");
    let current=selection_read(c)?.map(|s|s.revision).unwrap_or(0);
    ensure!(v["expected_revision"].as_u64()==Some(current),"calendar selection changed");
    let rows=tokio::time::timeout(Duration::from_secs(20),discover(c)).await??;
    let (urls,names)=select_discovered(&rows,&aliases)?;
    ensure!(crate::credentials::revision("ICLOUD_CALENDAR")==revision,"calendar credentials changed");
     let next=AppleSelection{revision:current.checked_add(1).context("calendar selection revision overflow")?,credential_revision:revision,aliases};
    selection_write(c,&next,current,owner)?;a.collections=urls;a.names=names;a.last_probe=None;
    Ok(json!({"saved":true,"revision":next.revision,"selected":next.aliases,"events_read":false,"live_verified":false}))
}
fn collections(c:&Calendar,a:&Apple)->Result<BTreeMap<String,String>>{
    let raw=std::env::var("ICLOUD_CALENDAR_COLLECTIONS").unwrap_or_default();
    let m:BTreeMap<String,String>=if let Some(s)=selection_read(c)?{
        ensure!(s.credential_revision==crate::credentials::revision("ICLOUD_CALENDAR")&&crate::credentials::dashboard_managed("ICLOUD_CALENDAR"),"calendar selection must be confirmed again");
        ensure!(a.collections.len()==s.aliases.len()&&s.aliases.iter().all(|id|a.collections.contains_key(id)),"calendar selection not loaded");a.collections.clone()
    }else if crate::credentials::dashboard_managed("ICLOUD_CALENDAR"){bail!("explicit calendar selection required")}else if raw.is_empty(){if auto_discover(){a.collections.clone()}else{BTreeMap::new()}}else{serde_json::from_str(&raw)?};
    ensure!((1..=5).contains(&m.len()),"select 1 to 5 calendars");
    let base=Url::parse("https://caldav.icloud.com/")?;let mut urls=HashSet::new();
    for (alias,url) in &m{ensure!(!alias.is_empty()&&alias.len()<=64&&alias.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-'),"invalid alias");let u=safe_apple(&base,url)?;ensure!(u.path()!="/"&&u.path().ends_with('/')&&urls.insert(u),"invalid collection");}
    Ok(m)
}
fn stamp(t:DateTime<Utc>)->String{t.format("%Y%m%dT%H%M%SZ").to_string()}
fn parse_utc(v:&str)->Result<DateTime<Utc>>{Ok(NaiveDateTime::parse_from_str(v,"%Y%m%dT%H%M%SZ")?.and_utc())}
fn unfolded(s:&str)->Vec<String>{let mut out:Vec<String>=Vec::new();for l in s.lines(){let l=l.trim_end_matches('\r');if l.starts_with([' ','\t']){if let Some(last)=out.last_mut(){last.push_str(&l[1..]);}}else if !l.is_empty(){out.push(l.to_owned());}}out}
fn duration(v:&str)->Result<CD>{
    // RFC 5545 nonnegative weeks/days/hours/minutes/seconds, bounded.
    let mut s=v.strip_prefix('P').context("invalid duration")?;let mut total=0i64;let mut time=false;let mut seen=HashSet::new();
    while !s.is_empty(){if let Some(r)=s.strip_prefix('T'){ensure!(!time&&!r.is_empty(),"invalid duration");time=true;s=r;continue}
        let n=s.bytes().take_while(u8::is_ascii_digit).count();ensure!(n>0&&n<=6&&n<s.len(),"invalid duration");let value:i64=s[..n].parse()?;let unit=s.as_bytes()[n] as char;ensure!(seen.insert(unit),"duplicate duration unit");
        let factor=match (time,unit){(false,'W')=>604800,(false,'D')=>86400,(true,'H')=>3600,(true,'M')=>60,(true,'S')=>1,_=>bail!("invalid duration unit")};total+=value*factor;s=&s[n+1..];
    }ensure!(total>0&&total<=366*86400,"duration limit");Ok(CD::seconds(total))
}
fn freebusy_periods(s:&str,a:DateTime<Utc>,b:DateTime<Utc>)->Result<Vec<(DateTime<Utc>,DateTime<Utc>)>>{
    let lines=unfolded(s);let envelope=lines.iter().filter(|l|l.starts_with("BEGIN:")||l.starts_with("END:")).map(String::as_str).collect::<Vec<_>>();
    ensure!(envelope==["BEGIN:VCALENDAR","BEGIN:VFREEBUSY","END:VFREEBUSY","END:VCALENDAR"],"invalid freebusy envelope");
    let mut start=None;let mut end=None;let mut uid=false;let mut dtstamp=false;let mut n=0;let mut busy=Vec::new();
    for l in &lines{let Some((k,v))=l.split_once(':')else{bail!("invalid calendar line")};match k{
        "DTSTART"=>{ensure!(start.is_none(),"duplicate start");start=Some(parse_utc(v)?);}
        "DTEND"=>{ensure!(end.is_none(),"duplicate end");end=Some(parse_utc(v)?);}
        "UID"=>{ensure!(!uid&&!v.is_empty(),"invalid UID");uid=true;}
        "DTSTAMP"=>{ensure!(!dtstamp,"duplicate DTSTAMP");parse_utc(v)?;dtstamp=true;}
        _ if k.starts_with("FREEBUSY")=>{ensure!(["FREEBUSY","FREEBUSY;FBTYPE=FREE","FREEBUSY;FBTYPE=BUSY","FREEBUSY;FBTYPE=BUSY-TENTATIVE","FREEBUSY;FBTYPE=BUSY-UNAVAILABLE"].contains(&k),"invalid busy type");for period in v.split(','){let(x,y)=period.split_once('/').context("invalid period")?;let x=parse_utc(x)?;let y=if y.starts_with('P'){x+duration(y)?}else{parse_utc(y)?};ensure!(y>x,"invalid period");n+=1;ensure!(n<=1000,"period limit");if k!="FREEBUSY;FBTYPE=FREE"&&x<b&&y>a{busy.push((x.max(a),y.min(b)));}}}
        _=>{}
    }}
    ensure!(start.is_none_or(|t|t<=a)&&end.is_none_or(|t|t>=b),"incomplete range");
    ensure!((start.is_some()&&end.is_some())||(uid&&dtstamp&&lines.iter().any(|l|l=="VERSION:2.0")),"incomplete freebusy");
    Ok(busy)
}
#[cfg(test)]fn freebusy(s:&str,a:DateTime<Utc>,b:DateTime<Utc>)->Result<()>{freebusy_periods(s,a,b).map(|_|())}
fn event_time(k:&str,v:&str,default:Option<chrono_tz::Tz>)->Result<(DateTime<Utc>,bool)>{
    let mut tz=default;let mut date=false;
    for p in k.split(';').skip(1){if let Some(x)=p.strip_prefix("TZID="){tz=Some(x.trim_matches('"').parse()?);}else if p=="VALUE=DATE"{date=true}else if p!="VALUE=DATE-TIME"{bail!("unsupported time parameter")}}
    if v.ends_with('Z'){ensure!(!date,"mixed date type");return Ok((parse_utc(v)?,false))}
    let tz=tz.context("timezone required")?;
    let d=if date||v.len()==8{date=true;NaiveDate::parse_from_str(v,"%Y%m%d")?.and_hms_opt(0,0,0).unwrap()}else{NaiveDateTime::parse_from_str(v,"%Y%m%dT%H%M%S")?};
    Ok((tz.from_local_datetime(&d).single().context("ambiguous time")?.with_timezone(&Utc),date))
}
fn without_alarms(s:&str)->Result<Vec<String>>{
 let mut out=Vec::new();let mut event=false;let mut alarm=false;
 for l in unfolded(s){match l.as_str(){"BEGIN:VEVENT"=>{ensure!(!event&&!alarm,"event nesting");event=true;out.push(l)},"END:VEVENT"=>{ensure!(event&&!alarm,"event nesting");event=false;out.push(l)},"BEGIN:VALARM"=>{ensure!(event&&!alarm,"alarm nesting");alarm=true},"END:VALARM"=>{ensure!(alarm,"alarm nesting");alarm=false},_ if alarm=>{ensure!(!l.starts_with("BEGIN:")&&!l.starts_with("END:"),"unsupported alarm nesting");},_=>out.push(l)}}ensure!(!alarm&&!event,"unclosed component");Ok(out)
}
fn schedule_periods(s:&str)->Result<Vec<(DateTime<Utc>,DateTime<Utc>)>>{
    let lines=without_alarms(s)?;ensure!(lines.first().is_some_and(|x|x=="BEGIN:VCALENDAR")&&lines.last().is_some_and(|x|x=="END:VCALENDAR"),"invalid event envelope");
    let default=Some(lines.iter().find_map(|x|x.strip_prefix("X-WR-TIMEZONE:")).map(|x|x.parse::<chrono_tz::Tz>()).transpose()?.unwrap_or(chrono_tz::Europe::Rome));
    let mut inside=false;let mut seen=0;let mut start=None;let mut end=None;let mut dur=None;let mut props=HashSet::new();let mut busy=Vec::new();let mut opaque=true;let mut cancelled=false;
    for line in &lines{
        if line=="BEGIN:VEVENT"{ensure!(!inside,"event nesting");inside=true;start=None;end=None;dur=None;props.clear();opaque=true;cancelled=false;continue}
        if line=="END:VEVENT"{ensure!(inside,"event nesting");inside=false;seen+=1;ensure!(seen<=1000,"event limit");
            let (x,date)=start.context("missing event start")?;ensure!(end.is_none()||dur.is_none(),"conflicting end");
            if let Some((y,d))=end{ensure!(date==d&&y>x,"invalid event range");}
            if let Some(d)=dur{ensure!(d>CD::zero(),"invalid duration");}
            if opaque&&!cancelled{let y=if let Some((y,_))=end{y}else if let Some(d)=dur{x+d}else if date{x+CD::hours(25)}else{x};if y>x{busy.push((x,y));}}
            continue
        }
        if !inside{continue}
        let(k,v)=line.split_once(':').context("invalid event")?;let key=k.split(';').next().unwrap_or("");
        ensure!(!matches!(key,"RRULE"|"RDATE"|"EXDATE"|"EXRULE"),"unexpanded recurrence");
        if ["DTSTART","DTEND","DURATION","TRANSP","STATUS"].contains(&key){ensure!(props.insert(key),"duplicate property");}
        match key{"DTSTART"=>start=Some(event_time(k,v,default)?),"DTEND"=>end=Some(event_time(k,v,default)?),"DURATION"=>dur=Some(duration(v)?),"TRANSP"=>{ensure!(matches!(v,"OPAQUE"|"TRANSPARENT"),"invalid transparency");opaque=v=="OPAQUE";},"STATUS"=>{ensure!(matches!(v,"CONFIRMED"|"TENTATIVE"|"CANCELLED"),"invalid status");cancelled=v=="CANCELLED";},"BEGIN"|"END"=>bail!("unexpected event nesting"),_=>{}}
    }
    ensure!(!inside,"unclosed event");Ok(busy)
}
#[cfg(test)]fn schedule(s:&str)->Result<()>{schedule_periods(s).map(|_|())}
fn recurring_periods(text:&str,a:DateTime<Utc>,b:DateTime<Utc>)->Result<Vec<(DateTime<Utc>,DateTime<Utc>)>>{
    use rrule::{RRuleSet,Tz};
    let lines=without_alarms(text)?;
    ensure!(lines.first().is_some_and(|x|x=="BEGIN:VCALENDAR")&&lines.last().is_some_and(|x|x=="END:VCALENDAR")&&b-a<=CD::days(31),"invalid recurrence envelope");
    let zone=lines.iter().find_map(|l|l.strip_prefix("X-WR-TIMEZONE:")).map(|x|x.parse::<chrono_tz::Tz>()).transpose()?.unwrap_or(chrono_tz::Europe::Rome);
    let mut events=Vec::<Vec<String>>::new();let mut event=None;
    for line in lines{
        if line=="BEGIN:VEVENT"{ensure!(event.is_none(),"nested event");event=Some(Vec::new());continue}
        if line=="END:VEVENT"{events.push(event.take().context("event nesting")?);continue}
        if let Some(e)=event.as_mut(){ensure!(!line.starts_with("BEGIN:")&&!line.starts_with("END:"),"unsupported event component");e.push(line)}
    }
    ensure!(event.is_none()&&!events.is_empty()&&events.len()<=1000,"recurrence event limit");
    let prop=|e:&Vec<String>,name:&str|->Result<Option<(String,String)>>{
        let mut values=e.iter().filter_map(|l|l.split_once(':')).filter(|(k,_)|k.split(';').next()==Some(name));let out=values.next().map(|(k,v)|(k.to_owned(),v.to_owned()));ensure!(values.next().is_none(),"duplicate recurrence property");Ok(out)
    };
    let mut by_uid:BTreeMap<String,Vec<Vec<String>>>=BTreeMap::new();
    for e in events{let uid=prop(&e,"UID")?.context("missing UID")?.1;ensure!(!uid.is_empty()&&uid.len()<=512,"invalid UID");by_uid.entry(uid).or_default().push(e);}
    let mut busy=Vec::new();
    for (_,series) in by_uid{
        let mut overrides=HashSet::new();let mut master=None;
        for e in &series{
            if let Some((k,v))=prop(e,"RECURRENCE-ID")?{
                ensure!(!k.contains("RANGE="),"unsupported range override");let (t,_)=event_time(&k,&v,Some(zone))?;ensure!(overrides.insert(t),"duplicate recurrence override");
                let cancelled=prop(e,"STATUS")?.is_some_and(|(_,v)|v=="CANCELLED");
                if !cancelled{let copy=format!("BEGIN:VCALENDAR\nX-WR-TIMEZONE:{zone}\nBEGIN:VEVENT\n{}\nEND:VEVENT\nEND:VCALENDAR",e.join("\n"));busy.extend(schedule_periods(&copy)?);}
            }else{ensure!(master.replace(e).is_none(),"duplicate recurrence master");}
        }
        let Some(e)=master else{continue};
        if prop(e,"STATUS")?.is_some_and(|(_,v)|v=="CANCELLED")||prop(e,"TRANSP")?.is_some_and(|(_,v)|v=="TRANSPARENT"){continue}
        ensure!(prop(e,"EXRULE")?.is_none(),"unsupported EXRULE");
        let (sk,sv)=prop(e,"DTSTART")?.context("recurrence start")?;let (start,date)=event_time(&sk,&sv,Some(zone))?;
        ensure!((a-start).num_days().abs()<=36525,"recurrence horizon");
        let end=prop(e,"DTEND")?.map(|(k,v)|event_time(&k,&v,Some(zone))).transpose()?;
        let dur=prop(e,"DURATION")?.map(|(_,v)|duration(&v)).transpose()?;
        ensure!(end.is_none()||dur.is_none(),"conflicting duration");
        let span=if let Some((end,end_date))=end{ensure!(date==end_date&&end>=start,"invalid recurring range");end-start}else if let Some(d)=dur{d}else if date{CD::hours(25)}else{CD::zero()};
        ensure!(span<=CD::days(31),"recurrence duration limit");
        if span==CD::zero(){continue}
        let mut rule_lines=Vec::new();
        // Keep local wall clock recurrence times across DST; date-only entries use local midnight.
        if sv.ends_with('Z'){rule_lines.push(format!("DTSTART:{sv}"))}
        else{let tz=sk.split(';').find_map(|p|p.strip_prefix("TZID=")).unwrap_or(zone.name()).trim_matches('"');let v=if date{format!("{sv}T000000")}else{sv};rule_lines.push(format!("DTSTART;TZID={tz}:{v}"));}
        if let Some((_,rule))=prop(e,"RRULE")?{
            let parts=rule.split(';').collect::<Vec<_>>();ensure!(parts.len()<=20&&parts.iter().any(|p|matches!(*p,"FREQ=DAILY"|"FREQ=WEEKLY"|"FREQ=MONTHLY"|"FREQ=YEARLY")),"unsupported frequency");
            let mut factor=1usize;for part in &parts{if part.starts_with("BY"){factor=factor.saturating_mul(part.split(',').count());}if let Some(n)=part.strip_prefix("COUNT="){ensure!(n.parse::<u32>().is_ok_and(|v|(1..=100000).contains(&v)),"recurrence count limit");}}
            ensure!(factor<=512,"recurrence complexity");rule_lines.push(format!("RRULE:{rule}"));
        }
        for l in e.iter().filter(|l|l.starts_with("RDATE")||l.starts_with("EXDATE")){ensure!(!l.contains("VALUE=PERIOD")&&l.len()<=8000,"unsupported recurrence date");let (k,v)=l.split_once(':').context("recurrence date")?;let name=k.split(';').next().unwrap_or("");let dates=v.split(',').map(|v|event_time(k,v,Some(zone)).map(|(t,_)|stamp(t))).collect::<Result<Vec<_>>>()?;rule_lines.push(format!("{name}:{}",dates.join(",")));}
        let set:RRuleSet=rule_lines.join("\n").parse()?;
        let utc=Tz::from(chrono_tz::UTC);let occurrences=set.after((a-span-CD::seconds(1)).with_timezone(&utc)).before((b+CD::seconds(1)).with_timezone(&utc)).all(2001);
        ensure!(!occurrences.limited&&occurrences.dates.len()<=2000,"recurrence limit");
        // DTSTART belongs to the recurrence set even when RRULE is absent.
        let mut starts=occurrences.dates.into_iter().map(|d|d.with_timezone(&Utc)).collect::<HashSet<_>>();
        if !rule_lines.iter().any(|l|l.starts_with("EXDATE:")&&l[7..].split(',').any(|v|v==stamp(start))){starts.insert(start);}
        for x in starts{if !overrides.contains(&x){let y=x+span;if x<b&&y>a{busy.push((x.max(a),y.min(b)));}}}
        ensure!(busy.len()<=2000,"busy interval limit");
    }
    Ok(busy.into_iter().filter(|(x,y)|*x<b&&*y>a).map(|(x,y)|(x.max(a),y.min(b))).collect())
}
fn query_periods(body:&str,a:DateTime<Utc>,b:DateTime<Utc>)->Result<Vec<(DateTime<Utc>,DateTime<Utc>)>>{
    let doc=xml(body)?;let mut busy=Vec::new();for row in rows(&doc)?{
        ensure!(child(row,DAV,"href").is_some(),"missing resource");
        if child(row,DAV,"status").is_some(){ensure!(good(row),"calendar resource failed");}
        let data=props(row).into_iter().filter(|x|tag(*x,CAL,"calendar-data")).collect::<Vec<_>>();
        ensure!(data.len()==1,"missing expanded schedule");let text=data[0].text().context("empty schedule")?;let parsed=schedule_periods(text).or_else(|_|recurring_periods(text,a,b))?;busy.extend(parsed);ensure!(busy.len()<=1000,"period limit");
    }Ok(busy)
}
async fn report_periods(c:&Calendar,u:&str,p:&str,url:&str,a:DateTime<Utc>,b:DateTime<Utc>)->Result<(&'static str,Vec<(DateTime<Utc>,DateTime<Utc>)>)>{
    let url=safe_apple(&Url::parse("https://caldav.icloud.com/")?,url)?;
    let range=format!("start=\"{}\" end=\"{}\"",stamp(a),stamp(b));
    let payload=format!("<c:free-busy-query xmlns:c=\"{CAL}\"><c:time-range {range}/></c:free-busy-query>");
    let r=c.http.request(Method::from_bytes(b"REPORT")?,url.clone()).basic_auth(u,Some(p)).header("Depth","1").header("Content-Type","application/xml").header("Accept","text/calendar").body(payload).send().await?;
    let status=r.status().as_u16();
    if status==200{let text=String::from_utf8(limited(r,MAX).await?)?;if let Ok(periods)=freebusy_periods(&text,a,b){return Ok(("freebusy",periods))}}
    else{ensure!([400,403,404,405,415,422,501].contains(&status),"Apple REPORT failed");}
    let fields=["UID","DTSTAMP","DTSTART","DTEND","DURATION","TRANSP","STATUS","RECURRENCE-ID","RRULE","RDATE","EXDATE","EXRULE"].iter().map(|n|format!("<c:prop name=\"{n}\"/>")).collect::<String>();
    let body=format!("<c:calendar-query xmlns:d=\"DAV:\" xmlns:c=\"{CAL}\"><d:prop><c:calendar-data><c:comp name=\"VCALENDAR\"><c:prop name=\"VERSION\"/><c:prop name=\"X-WR-TIMEZONE\"/><c:comp name=\"VEVENT\">{fields}</c:comp></c:comp><c:expand {range}/></c:calendar-data></d:prop><c:filter><c:comp-filter name=\"VCALENDAR\"><c:comp-filter name=\"VEVENT\"><c:time-range {range}/></c:comp-filter></c:comp-filter></c:filter></c:calendar-query>");
    let r=c.http.request(Method::from_bytes(b"REPORT")?,url).basic_auth(u,Some(p)).header("Depth","1").header("Content-Type","application/xml").header("Accept","application/xml").body(body).send().await?;
    ensure!(r.status().as_u16()==207,"Apple calendar query failed");let busy=query_periods(&String::from_utf8(limited(r,MAX).await?)?,a,b)?.into_iter().filter(|(x,y)|*x<b&&*y>a).map(|(x,y)|(x.max(a),y.min(b))).collect();Ok(("calendar_query",busy))
}
// Share only coarse owner-authorized categories, never event titles, places,
 // attendees, notes or raw calendar data with the model.
fn lesson_title(s:&str)->bool{
    let t=s.to_lowercase();let words=t.split(|c:char|!c.is_alphabetic()).collect::<Vec<_>>();
    !words.iter().any(|w|matches!(*w,"privato"|"private"|"medica"|"medico"|"terapia"))&&words.iter().any(|w|matches!(*w,"lezione"|"lezioni"|"lecture"|"lectures"|"class"|"classes"|"lesson"|"lessons"))
}
fn agenda_categories(body:&str,a:DateTime<Utc>,b:DateTime<Utc>)->Result<(bool,bool,usize)>{
    let doc=xml(body)?;let mut lesson=false;let mut busy=false;let mut count=0usize;
    for row in rows(&doc)?{
        ensure!(child(row,DAV,"href").is_some(),"missing resource");
        if child(row,DAV,"status").is_some(){ensure!(good(row),"calendar resource failed");}
        let data=props(row).into_iter().filter(|x|tag(*x,CAL,"calendar-data")).collect::<Vec<_>>();
        ensure!(data.len()==1,"missing expanded schedule");
        let text=data[0].text().context("empty schedule")?;
        // Transparent events are still real activities. Use opaque copies only
        // for categorization, never for availability or booking.
        let activity=text.replace("TRANSP:TRANSPARENT","TRANSP:OPAQUE");
        let periods=schedule_periods(&activity).or_else(|_|recurring_periods(&activity,a,b))?;
        if !periods.iter().any(|(x,y)|*x<b&&*y>a){continue}
        busy=true;count+=1;
        let lines=without_alarms(text)?;
        // Conservative for recurrence overrides and private events: never infer
        // a lesson from an ambiguous resource or a private classification.
        let titles=lines.iter().filter_map(|l|l.strip_prefix("SUMMARY:")).collect::<Vec<_>>();
        let private=lines.iter().any(|l|l=="CLASS:PRIVATE"||l=="CLASS:CONFIDENTIAL");
        if !private&&!titles.is_empty()&&titles.iter().all(|t|lesson_title(t)){lesson=true}
    }Ok((lesson,busy,count))
}
async fn agenda_report(c:&Calendar,u:&str,p:&str,url:&str,body:&str,a:DateTime<Utc>,b:DateTime<Utc>)->Result<(bool,bool,usize)>{
    let url=safe_apple(&Url::parse("https://caldav.icloud.com/")?,url)?;
    let r=c.http.request(Method::from_bytes(b"REPORT")?,url).basic_auth(u,Some(p)).header("Depth","1").header("Content-Type","application/xml").header("Accept","application/xml").body(body.to_owned()).send().await?;
    ensure!(r.status().as_u16()==207,"Apple calendar query failed");
    agenda_categories(&String::from_utf8(limited(r,MAX).await?)?,a,b)
}
pub const AGENDA_PERIODS:&[&str]=&["today","tomorrow","this_week","next_week","weekend","monday","tuesday","wednesday","thursday","friday","saturday","sunday"];
pub fn agenda_period(text:&str)->Option<&'static str>{
    let lower=text.to_lowercase().replace(['?','!','.',',','’'], " ");
    let t=lower.split_whitespace().collect::<Vec<_>>().join(" ");
    let asks_owner=["cosa fai","che fai","che cosa fai","programmi hai","hai lezione","finisci lezione","hai impegni","sei libero","sei libera","quando sei liber","quando puoi","ti va","ti andrebbe","ti invito","ti inviterei","puoi venire","riesci a venire","ci sei","what are you doing","are you free","do you have class","your plans","com è andata oggi","com'è andata oggi"].iter().any(|q|t.contains(q));
    if !asks_owner{return None}
    let mut matched=None;
    for (word,period) in [("prossima settimana","next_week"),("settimana prossima","next_week"),("questa settimana","this_week"),("fine settimana","weekend"),("weekend","weekend"),("domani","tomorrow"),("tomorrow","tomorrow"),("lunedì","monday"),("martedì","tuesday"),("mercoledì","wednesday"),("giovedì","thursday"),("venerdì","friday"),("sabato","saturday"),("domenica","sunday"),("oggi","today"),("today","today"),("stasera","today")]{
        if format!(" {t} ").contains(&format!(" {word} ")){
            if matched.is_some_and(|p|p!=period){return None}matched=Some(period);
        }
    }
    matched
}
fn period_dates(today:NaiveDate,period:&str)->Result<(NaiveDate,NaiveDate)>{
    let weekday=today.weekday().num_days_from_monday() as i64;
    let (offset,days)=match period{
        "today"=>(0,1),"tomorrow"=>(1,1),"this_week"=>(0,7-weekday),"next_week"=>(7-weekday,7),
        "weekend"=>if weekday==6{(0,1)}else{(5-weekday,2)},
        _=>{let day=["monday","tuesday","wednesday","thursday","friday","saturday","sunday"].iter().position(|v|*v==period).context("invalid agenda period")? as i64;((day-weekday).rem_euclid(7),1)}
    };
    let a=today.checked_add_signed(CD::days(offset)).context("day start")?;
    let b=a.checked_add_signed(CD::days(days)).context("day end")?;
    Ok((a,b))
}
pub async fn agenda_summary(c:&Calendar,period:&str)->Value{
    let result=tokio::time::timeout(Duration::from_secs(20),async{
        let today=Utc::now().with_timezone(&chrono_tz::Europe::Rome).date_naive();
        let (date,end_date)=period_dates(today,period)?;
        let a=chrono_tz::Europe::Rome.from_local_datetime(&date.and_hms_opt(0,0,0).context("day start")?).single().context("day start")?.with_timezone(&Utc);
        let b=chrono_tz::Europe::Rome.from_local_datetime(&end_date.and_hms_opt(0,0,0).context("day end")?).single().context("day end")?.with_timezone(&Utc);
        let urls=selected(c).await?;let (u,p)=apple_credentials()?;
        let range=format!("start=\"{}\" end=\"{}\"",stamp(a),stamp(b));
        let fields=["UID","DTSTAMP","DTSTART","DTEND","DURATION","TRANSP","STATUS","RECURRENCE-ID","RRULE","RDATE","EXDATE","EXRULE","SUMMARY","CLASS"].iter().map(|n|format!("<c:prop name=\"{n}\"/>")).collect::<String>();
        let body=format!("<c:calendar-query xmlns:d=\"DAV:\" xmlns:c=\"{CAL}\"><d:prop><c:calendar-data><c:comp name=\"VCALENDAR\"><c:prop name=\"VERSION\"/><c:prop name=\"X-WR-TIMEZONE\"/><c:comp name=\"VEVENT\">{fields}</c:comp></c:comp><c:expand {range}/></c:calendar-data></d:prop><c:filter><c:comp-filter name=\"VCALENDAR\"><c:comp-filter name=\"VEVENT\"><c:time-range {range}/></c:comp-filter></c:comp-filter></c:filter></c:calendar-query>");
        let names=c.apple.lock().await.names.clone();
        let fallback=body.replace(&format!("<c:expand {range}/>"),"");
        let jobs=urls.iter().map(|(alias,url)|{let body=&body;let fallback=&fallback;let u=&u;let p=&p;async move{
            let first=agenda_report(c,u,p,url,body,a,b).await;
            let (l,busy,count)=match first{Ok(v) if v.2>0=>v,_=>agenda_report(c,u,p,url,fallback,a,b).await?};
            Ok::<_,anyhow::Error>((alias.clone(),l,busy,count))
        }});
        let mut lesson=false;let mut busy=false;let mut school=false;let mut verified=true;let mut calendars=Vec::new();
        for r in futures_util::future::join_all(jobs).await{
            match r{
                Ok((alias,l,b,n))=>{let name=names.get(&alias).map(String::as_str).unwrap_or("Calendario");lesson|=l;busy|=b;school|=b&&matches!(name.to_lowercase().as_str(),"scuola"|"university"|"school"|"università");calendars.push(json!({"name":name,"event_resources":n,"verified":true}));},
                Err(_)=>{verified=false;calendars.push(json!({"verified":false,"error":"calendar_query_failed"}));}
            }
        }
        Ok::<Value,anyhow::Error>(json!({"verified":verified,"date":date.to_string(),"end_date_exclusive":end_date.to_string(),"period":period,"lesson":lesson,"busy":busy,"school_commitment":school,"calendars":calendars,"detail_level":"category_only"}))
    }).await;
    match result{Ok(Ok(v))=>v,_=>json!({"verified":false,"detail_level":"none"})}
}
/// The value after the parameters, whose quotes may hold a colon.
fn value_of(line:&str)->Option<&str>{let mut quoted=false;line.char_indices().find(|(_,c)|{if *c=='"'{quoted=!quoted;}*c==':'&&!quoted}).map(|(i,_)|&line[i+1..])}
// Titles and times: for the owner, and for others only where plugins.rs says "full".
fn titled_events(body:&str,a:DateTime<Utc>,b:DateTime<Utc>)->Result<Vec<(DateTime<Utc>,DateTime<Utc>,String,String,String)>>{
    let doc=xml(body)?;let mut out=Vec::new();
    for row in rows(&doc)?{
        let href=child(row,DAV,"href").and_then(|n|n.text()).unwrap_or("").trim().to_owned();
        for data in props(row).into_iter().filter(|x|tag(*x,CAL,"calendar-data")){
            let text=data.text().context("empty schedule")?.replace("TRANSP:TRANSPARENT","TRANSP:OPAQUE");
            let lines=without_alarms(&text)?;
            let zone=lines.iter().find(|l|l.starts_with("X-WR-TIMEZONE:")).cloned().unwrap_or_else(||"X-WR-TIMEZONE:Europe/Rome".into());
            for event in lines.split(|l|l=="BEGIN:VEVENT").skip(1){
                let end=event.iter().position(|l|l=="END:VEVENT").context("event nesting")?;let event=&event[..end];
                let field=|name:&str|event.iter().find(|l|l.split([':',';']).next()==Some(name)).and_then(|l|value_of(l)).map(|v|v.replace("\\,",",").replace("\\;",";").replace("\\n"," ").replace("\\N"," ").replace("\\\\","\\").chars().take(160).collect::<String>());
                let title=field("SUMMARY").unwrap_or_else(||"Impegno".into());let place=field("LOCATION").unwrap_or_default();
                let copy=format!("BEGIN:VCALENDAR\n{zone}\nBEGIN:VEVENT\n{}\nEND:VEVENT\nEND:VCALENDAR",event.join("\n"));
                // One unusual event must not hide the rest of the day.
                let Ok(periods)=schedule_periods(&copy).or_else(|_|recurring_periods(&copy,a,b))else{continue};
                out.extend(periods.into_iter().filter(|(x,y)|*x<b&&*y>a).map(|(x,y)|(x,y,title.clone(),place.clone(),href.clone())));
            }
        }
    }
    out.sort();out.dedup_by(|a,b|(a.0,a.1,&a.2,&a.3)==(b.0,b.1,&b.2,&b.3));Ok(out)
}
/// Where an event takes place stays with the owner, even where titles are allowed.
pub async fn owner_agenda(c:&Calendar,days:i64)->Value{without_places(read_agenda(c,Utc::now(),Utc::now()+CD::days(days),chrono_tz::Europe::Rome).await)}
fn without_places(mut v:Value)->Value{
    for e in v["events"].as_array_mut().into_iter().flatten(){if let Some(o)=e.as_object_mut(){o.remove("place");o.remove("id");}}v
}
/// The owner's next two weeks where the owner is now, places included: only for the owner's own chat.
pub async fn private_agenda(c:&Calendar)->Value{
    let tz=crate::companion::zone(&c.store);
    let revision=(crate::credentials::revision("ICLOUD_CALENDAR"),selection_read(c).ok().flatten().map(|s|s.revision),tz);
    let mut cache=c.agenda.lock().await;
    if let Some((at,old,v))=cache.as_ref(){if at.elapsed()<Duration::from_secs(600)&&*old==revision{return v.clone()}}
    let v=read_agenda(c,Utc::now(),Utc::now()+CD::days(14),tz).await;
    *cache=(v["complete"]==true).then(||(Instant::now(),revision,v.clone()));v
}
/// A week the owner asks about, however far: places and ids included.
pub(crate) async fn week_from(c:&Calendar,day:&str,tz:chrono_tz::Tz)->Result<Value>{
    let day=NaiveDate::parse_from_str(day,"%Y-%m-%d")?;ensure!((day-Utc::now().date_naive()).num_days().abs()<=1830,"invalid calendar day");
    let a=tz.from_local_datetime(&day.and_hms_opt(0,0,0).unwrap()).earliest().context("ambiguous time")?.with_timezone(&Utc);
    Ok(read_agenda(c,a,a+CD::days(7),tz).await)
}
async fn read_agenda(c:&Calendar,a:DateTime<Utc>,b:DateTime<Utc>,tz:chrono_tz::Tz)->Value{
    let result=tokio::time::timeout(Duration::from_secs(12),async{
        let urls=selected(c).await?;let (u,p)=apple_credentials()?;
        let range=format!("start=\"{}\" end=\"{}\"",stamp(a),stamp(b));
        let fields=["UID","DTSTAMP","DTSTART","DTEND","DURATION","TRANSP","STATUS","RECURRENCE-ID","RRULE","RDATE","EXDATE","EXRULE","SUMMARY","LOCATION"].iter().map(|n|format!("<c:prop name=\"{n}\"/>")).collect::<String>();
        let body=format!("<c:calendar-query xmlns:d=\"DAV:\" xmlns:c=\"{CAL}\"><d:prop><c:calendar-data><c:comp name=\"VCALENDAR\"><c:prop name=\"VERSION\"/><c:prop name=\"X-WR-TIMEZONE\"/><c:comp name=\"VEVENT\">{fields}</c:comp></c:comp><c:expand {range}/></c:calendar-data></d:prop><c:filter><c:comp-filter name=\"VCALENDAR\"><c:comp-filter name=\"VEVENT\"><c:time-range {range}/></c:comp-filter></c:comp-filter></c:filter></c:calendar-query>");
        let jobs=urls.values().map(|url|{let (u,p,body)=(&u,&p,&body);async move{
            let url=safe_apple(&Url::parse("https://caldav.icloud.com/")?,url)?;
            let r=c.http.request(Method::from_bytes(b"REPORT")?,url.clone()).basic_auth(u,Some(p)).header("Depth","1").header("Content-Type","application/xml").header("Accept","application/xml").body(body.clone()).send().await?;
            ensure!(r.status().as_u16()==207,"Apple calendar query failed");
            let base=safe_apple(&url,url.as_str())?;
            titled_events(&String::from_utf8(limited(r,MAX).await?)?,a,b)?.into_iter().map(|(x,y,t,p,href)|Ok((x,y,t,p,safe_apple(&base,&href)?.to_string()))).collect::<Result<Vec<_>>>()
        }});
        let mut events=Vec::new();let mut complete=true;
        for r in futures_util::future::join_all(jobs).await{match r{Ok(v)=>events.extend(v),Err(_)=>complete=false}}
        events.sort();
        let ids=events.iter().map(|e|(event_id(&e.4,e.0),e.4.clone())).collect::<Vec<_>>();
        {let mut shown=c.shown.lock().await;if shown.len()>5000{shown.clear();}shown.extend(ids);}
        Ok::<_,anyhow::Error>(json!({"complete":complete,"events":events.iter().map(|(x,y,t,place,href)|{let f=|d:&DateTime<Utc>|d.with_timezone(&tz).format("%Y-%m-%d %H:%M").to_string();let mut e=json!({"id":event_id(href,*x),"title":t,"from":f(x),"to":f(y)});if !place.is_empty(){e["place"]=json!(place);}e}).collect::<Vec<_>>()}))
    }).await;
    match result{Ok(Ok(v))=>v,_=>json!({"available":false})}
}
/// Names one event in what Ghost reads, without showing where it is kept.
fn event_id(href:&str,from:DateTime<Utc>)->String{format!("{:x}",Sha256::digest(format!("{href} {}",stamp(from)).as_bytes()))[..12].to_owned()}
/// The day as a contact may know it. Titles only where the owner allows them.
pub async fn day_for(c:&Calendar,period:&str,titles:bool)->Value{
    let look=async{
        if !titles{return agenda_summary(c,period).await}
        let (mut v,all)=tokio::join!(agenda_summary(c,period),owner_agenda(c,15));
        if v["verified"]==true&&all["complete"]==true{
            let (a,b)=(v["date"].as_str().unwrap_or("").to_owned(),v["end_date_exclusive"].as_str().unwrap_or("").to_owned());
            v["events"]=on_days(&all,&a,&b);
        }
        v
    };
    tokio::time::timeout(Duration::from_secs(8),look).await.unwrap_or_else(|_|json!({"verified":false,"period":period,"detail_level":"none"}))
}
/// Local times start with the date, so they compare as text.
fn on_days(agenda:&Value,a:&str,b:&str)->Value{
    json!(agenda["events"].as_array().into_iter().flatten().filter(|e|e["from"].as_str().is_some_and(|x|x<b)&&e["to"].as_str().is_some_and(|y|y>a)).collect::<Vec<_>>())
}
pub fn shareable_day(v:&Value)->Value{
    if v["events"].is_array(){return json!({"verified":v["verified"],"busy":v["busy"],"appointments":v["events"],"date":v["date"],"end_date_exclusive":v["end_date_exclusive"],"period":v["period"],"lesson":v["lesson"],"absence_is_not_free_time":true})}
    json!({"verified":v["verified"],"lesson":v["lesson"],"busy":v["busy"],"school_commitment":v["school_commitment"],"date":v["date"],"end_date_exclusive":v["end_date_exclusive"],"period":v["period"],"detail_level":"category_only","absence_is_not_free_time":true})
}
pub(crate) fn reply_day(v:&Value,group:bool)->Value{
    if !group{return shareable_day(v)}
    json!({"verified":v["verified"],"busy":if v["verified"]==true{v["busy"].clone()}else{Value::Null},"date":v["date"],"period":v["period"],"end_date_exclusive":v["end_date_exclusive"],"detail_level":"availability_only","absence_is_not_free_time":true})
}
#[cfg(test)]mod group_availability_tests{use super::*;#[test]fn group_summary_never_contains_private_categories(){let v=json!({"verified":true,"busy":true,"lesson":true,"school_commitment":true,"calendars":[{"name":"private"}]});let r=reply_day(&v,true);assert_eq!(r["busy"],true);assert!(r.get("lesson").is_none()&&r.get("school_commitment").is_none()&&r.get("calendars").is_none());assert!(reply_day(&json!({"verified":false,"busy":false}),true)["busy"].is_null());}}
async fn report(c:&Calendar,u:&str,p:&str,url:&str,a:DateTime<Utc>,b:DateTime<Utc>)->Result<&'static str>{Ok(report_periods(c,u,p,url,a,b).await?.0)}
async fn selected(c:&Calendar)->Result<BTreeMap<String,String>>{
    let mut state=c.apple.lock().await;
    if collections(c,&state).is_err()&&auto_discover(){refresh_apple(c,&mut state).await?;}
    collections(c,&state)
}
fn requested_range(v:&Value)->Result<(DateTime<Utc>,DateTime<Utc>)>{
    let a=DateTime::parse_from_rfc3339(v["start"].as_str().context("start required")?)?.with_timezone(&Utc);
    let b=DateTime::parse_from_rfc3339(v["end"].as_str().context("end required")?)?.with_timezone(&Utc);
    ensure!(b>a&&b-a<=CD::days(31)&&b>Utc::now(),"invalid calendar range");Ok((a,b))
}
// Typed adapter registry: only configured provider calendars can be read.
// "both" is an intersection of verified free time, never an optimistic fallback.
fn google_selected_ids()->Result<Vec<String>>{
    let raw=std::env::var("V12_GOOGLE_CALENDAR_IDS").unwrap_or_else(|_|"primary".into());
    let ids=raw.split(',').map(str::trim).map(str::to_owned).collect::<Vec<_>>();
    ensure!((1..=5).contains(&ids.len())&&ids.iter().all(|id|!id.is_empty()&&id.len()<=256&&!id.chars().any(char::is_control))&&ids.iter().collect::<HashSet<_>>().len()==ids.len(),"invalid configured Google calendar scope");
    Ok(ids)
}
pub(crate) async fn guardian_adapter_health(c:&Calendar)->Value{
    let apple=apple_status(c).await;let google=google_status(c).await;
    json!({"icloud":{"configured":apple["configured"],"credentials_present":apple["credentials_present"],"verified":apple["live_verified"],"selected":apple["calendar_count"]},"google":{"configured":google["configured"],"connected":google["connected"],"selected_scope_valid":google_selected_ids().is_ok()},"external_actions":0})
}
pub async fn call_context(c:&Calendar,v:&Value)->Result<Value>{
    let (a,b)=requested_range(v)?;let aliases=v["calendar_ids"].as_array().context("calendar aliases required")?;
    ensure!((1..=5).contains(&aliases.len()),"calendar count");
    if v["provider"]=="google"{return google_call_context(c,v,a,b).await}
    ensure!(v["provider"].is_null()||v["provider"]=="icloud","invalid provider");
    let revision=crate::credentials::revision("ICLOUD_CALENDAR");let selection=selection_read(c)?.map(|s|s.revision);
    let urls=selected(c).await?;let (u,p)=apple_credentials()?;let mut jobs=Vec::new();
    let mut seen=HashSet::new();
    for alias in aliases{let alias=alias.as_str().context("calendar alias")?;ensure!(seen.insert(alias),"duplicate alias");jobs.push(report_periods(c,&u,&p,urls.get(alias).context("calendar not selected")?,a,b));}
    let mut periods=Vec::new();
    for result in futures_util::future::join_all(jobs).await{periods.extend(result?.1);}
    ensure!(crate::credentials::revision("ICLOUD_CALENDAR")==revision&&selection_read(c)?.map(|s|s.revision)==selection,"calendar selection or credentials changed");
    let merged=merge(periods);
    ensure!(merged.len()<=100,"too many busy periods");
    Ok(json!({"label":"owner-authorized calendar availability","start":a.to_rfc3339(),"end":b.to_rfc3339(),"busy":merged.iter().map(|(x,y)|json!({"start":x.to_rfc3339(),"end":y.to_rfc3339()})).collect::<Vec<_>>(),"expires_at":(Utc::now()+CD::minutes(10)).to_rfc3339(),"event_details_shared":false}))
}
fn merge(mut periods:Vec<(DateTime<Utc>,DateTime<Utc>)>)->Vec<(DateTime<Utc>,DateTime<Utc>)>{
    periods.sort_by_key(|(x,_)|*x);let mut out:Vec<(DateTime<Utc>,DateTime<Utc>)>=Vec::new();
    for (x,y) in periods{if let Some(last)=out.last_mut(){if x<=last.1{last.1=last.1.max(y);continue}}out.push((x,y));}out
}
/// Busy times over every connected calendar. One that cannot be read fails the
/// whole answer: half a calendar would call a taken hour free.
pub async fn availability(c:&Calendar,a:DateTime<Utc>,b:DateTime<Utc>)->Result<Value>{
    let apple=if apple_credentials().is_ok(){Some(selected(c).await?.into_keys().collect::<Vec<_>>())}else{None};
    let google=if google_status(c).await["connected"]==true{Some(google_selected_ids()?)}else{None};
    let asks=[("icloud",apple),("google",google)].into_iter().filter_map(|(p,ids)|Some(json!({"provider":p,"calendar_ids":ids?,"start":a.to_rfc3339(),"end":b.to_rfc3339()}))).collect::<Vec<_>>();
    ensure!(!asks.is_empty(),"no calendar connected");
    combine(futures_util::future::join_all(asks.iter().map(|v|call_context(c,v))).await.into_iter().collect::<Result<Vec<_>>>()?)
}
fn combine(rows:Vec<Value>)->Result<Value>{
    let time=|v:&Value|->Result<DateTime<Utc>>{Ok(DateTime::parse_from_rfc3339(v.as_str().context("busy period")?)?.with_timezone(&Utc))};
    let mut busy=Vec::new();
    for p in rows.iter().flat_map(|r|r["busy"].as_array().into_iter().flatten()){busy.push((time(&p["start"])?,time(&p["end"])?))}
    let mut out=rows.into_iter().next().context("no calendar connected")?;
    if let Some(o)=out.as_object_mut(){o.remove("provider");}
    out["busy"]=json!(merge(busy).iter().map(|(x,y)|json!({"start":x.to_rfc3339(),"end":y.to_rfc3339()})).collect::<Vec<_>>());Ok(out)
}
/// Titles of the timed events that touch this local interval.
pub(crate) fn titles_between(agenda:&Value,from:&str,to:&str)->String{
    on_days(agenda,from,to).as_array().into_iter().flatten().filter_map(|e|e["title"].as_str().map(|t|format!("«{t}»"))).collect::<Vec<_>>().join(", ")
}
/// The calendars the owner chose, by alias and name.
pub(crate) async fn writable(c:&Calendar)->Result<Vec<(String,String)>>{
    let urls=selected(c).await?;let names=c.apple.lock().await.names.clone();
    Ok(urls.into_keys().map(|a|{let n=names.get(&a).cloned().unwrap_or_default();(a,n)}).collect())
}
pub(crate) async fn accounts(c:&Calendar)->(Value,Value){(apple_status(c).await,google_status(c).await)}
static BOOK_LOCK:Mutex<()>=Mutex::const_new(());
pub async fn book(s:&App,meeting:&Value,request:&Value)->Result<Value>{
    ensure!(crate::plugins::may_book(&s.store),"native calendar writes disabled");
    ensure!(request["confirmed_by_user"]==true,"explicit owner approval required");
    write_event(s,meeting,request,true).await
}
/// What the owner asked for in their own chat. They are told what it collides with, so an
/// hour that is taken, or that cannot be checked, does not stop it.
pub(crate) async fn book_for_owner(s:&App,meeting:&Value,alias:&str)->Result<Value>{
    ensure!(crate::plugins::owner_may_book(&s.store),"native calendar writes disabled");
    let id=meeting["record_id"].as_str().context("meeting ID required")?;
    write_event(s,meeting,&json!({"calendar_alias":alias,"request_id":format!("event-{id}")}),false).await
}
async fn write_event(s:&App,meeting:&Value,request:&Value,free_only:bool)->Result<Value>{
    let alias=request["calendar_alias"].as_str().context("calendar alias required")?;
    let request_id=request["request_id"].as_str().context("request ID required")?;
    ensure!(crate::valid_id(request_id),"invalid request ID");
    let id=meeting["record_id"].as_str().context("meeting ID required")?;
    let data=&meeting["data"];ensure!(data["state"]=="confirmed","meeting not confirmed");
    let (a,b)=requested_range(data)?;
    let title=data["title"].as_str().context("meeting title")?;
    ensure!(!title.trim().is_empty()&&title.len()<=512,"invalid title");
    let _guard=BOOK_LOCK.lock().await;
    let key=format!("calendar:{id}");
    let fp=crate::store::fingerprint("icloud_book",&json!({"meeting":id,"alias":alias,"start":a.to_rfc3339(),"end":b.to_rfc3339(),"title":title}));
    if let Some(mut v)=s.store.replay(&key,&fp)?{v["external_event_id"]=v["message_id"].clone();v["meeting_id"]=json!(id);v["calendar_alias"]=json!(alias);return Ok(v)}
    let urls=selected(&s.calendar).await?;
    let chosen=urls.get(alias).context("calendar not selected")?;
    let (u,p)=apple_credentials()?;
    // Verify the exact selected calendars; any unknown availability blocks the write.
    if free_only{
        let periods=futures_util::future::join_all(urls.values().map(|url|report_periods(&s.calendar,&u,&p,url,a,b))).await;
        for r in periods{ensure!(r?.1.is_empty()||request["overlap_shown"]==true,"calendar busy");}
    }
    ensure!(id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_'),"invalid meeting ID");
    // Same id as the events already saved, or they would appear twice.
    let uid=format!("{id}@wacopilot.local");
    let mut url=safe_apple(&Url::parse("https://caldav.icloud.com/")?,chosen)?;
    url.path_segments_mut().map_err(|_|anyhow::anyhow!("invalid collection"))?.pop_if_empty().push(&format!("{id}.ics"));
    // Everything written by Ghost looks the same: the mark before the title, and when it was added.
    let mut marked=meeting.clone();
    marked["data"]["title"]=json!(format!("{} {}",crate::organizer::MARK,title.trim().trim_start_matches(crate::organizer::MARK).trim()));
    marked["data"]["note"]=json!(format!("Aggiunto da Ghost il {}",Utc::now().with_timezone(&crate::companion::zone(&s.store)).format("%d/%m/%Y alle %H:%M")));
    let ics=crate::workspace::meeting(&marked)?["ics"].as_str().context("calendar export")?.to_owned();
    ensure!(ics.contains(&format!("UID:{uid}\r\n")),"UID mismatch");
    if !s.store.claim_bound(&key,&fp)?{return s.store.replay(&key,&fp)?.context("missing journal")}
    // If-None-Match prevents a second creation even if the client loses the response.
    let r=s.calendar.http.put(url.clone()).basic_auth(&u,Some(&p)).header("If-None-Match","*").header("Content-Type","text/calendar; charset=utf-8").body(ics).send().await;
    // A refusal is a refusal whatever its number: only silence or a server fault leaves a doubt.
    let code=r.as_ref().map(|r|r.status().as_u16()).unwrap_or(0);
    let (state,remote)=match code{200..=299=>("accepted",uid),412=>("already_exists_unverified",String::new()),400..=499|507=>("failed",String::new()),_=>("unknown_no_retry",String::new())};
    crate::ops_log::emit("calendar","event_add",match code{200..=299=>"accepted",401=>"refused_401",403=>"refused_403",404=>"refused_404",405=>"refused_405",412=>"already_exists",400..=499|507=>"refused",0=>"no_answer",_=>"server_fault"},1,0);
    s.store.finish(&key,state,&remote)?;*s.calendar.agenda.lock().await=None;
    Ok(json!({"state":state,"external_event_id":remote,"calendar_alias":alias,"meeting_id":id,"retry_unknown":false,"availability_checked":true}))
}
/// One event as it is in the calendar now. `etag` is its version: a change is written
/// only over the version the owner was shown.
pub(crate) struct Kept{pub url:String,pub etag:String,pub title:String,pub from:DateTime<Utc>,pub to:DateTime<Utc>,pub all_day:bool,ics:String}
#[cfg(test)]impl Kept{pub(crate) fn sample(from:&str,to:&str,all_day:bool)->Self{let t=|v:&str|DateTime::parse_from_rfc3339(v).unwrap().to_utc();Self{url:"u".into(),etag:"\"1\"".into(),title:"Dentista".into(),from:t(from),to:t(to),all_day,ics:String::new()}}}
/// The lines of the only event of a file, with what is inside it (alarms) marked false.
fn own_lines(lines:&[String])->Vec<(usize,bool)>{
    let mut inside=false;let mut nested=0;let mut out=Vec::new();
    for (i,l) in lines.iter().enumerate(){match l.as_str(){
        "BEGIN:VEVENT"=>inside=true,"END:VEVENT"=>inside=false,
        _ if inside=>{if l.starts_with("BEGIN:"){nested+=1}out.push((i,nested==0));if l.starts_with("END:"){nested-=1}},_=>{}}}
    out
}
fn name_of(line:&str)->&str{line.split([':',';']).next().unwrap_or("")}
/// What can be moved or deleted safely: one appointment, only the owner's. In a series the
/// others would change too, and with guests iCloud would write to them.
fn kept(url:&str,etag:&str,ics:String)->Result<Kept>{
    let lines=unfolded(&ics);ensure!(lines.iter().filter(|l|*l=="BEGIN:VEVENT").count()==1,"event repeats");
    let own=own_lines(&lines).into_iter().filter(|x|x.1).map(|(i,_)|&lines[i]).collect::<Vec<_>>();
    let field=|name:&str|own.iter().find(|l|name_of(l)==name).copied();
    ensure!(["RRULE","RDATE","RECURRENCE-ID"].iter().all(|n|field(n).is_none()),"event repeats");
    ensure!(["ATTENDEE","ORGANIZER"].iter().all(|n|field(n).is_none()),"event has guests");
    let zone=lines.iter().find_map(|l|l.strip_prefix("X-WR-TIMEZONE:")).and_then(|z|z.parse().ok()).unwrap_or(chrono_tz::Europe::Rome);
    let time=|l:&String|{let (k,v)=l.split_once(':').context("event time")?;event_time(k,v,Some(zone))};
    let (from,all_day)=time(field("DTSTART").context("event start")?)?;
    let to=match (field("DTEND"),field("DURATION")){(Some(l),_)=>time(l)?.0,(None,Some(l))=>from+duration(l.split_once(':').context("event length")?.1)?,(None,None)=>from+CD::days(i64::from(all_day))};
    ensure!(to>=from,"invalid event range");
    let title=field("SUMMARY").and_then(|l|value_of(l)).map(|v|v.replace("\\,",",").replace("\\;",";").replace("\\n"," ").replace("\\N"," ").replace("\\\\","\\").chars().take(160).collect()).unwrap_or_else(||"Impegno".into());
    Ok(Kept{url:url.into(),etag:etag.into(),title,from,to,all_day,ics})
}
/// The same event at another time: everything else in it stays as it was.
fn moved(e:&Kept,from:DateTime<Utc>,to:DateTime<Utc>,now:DateTime<Utc>)->Result<String>{
    let lines=unfolded(&e.ics);let own=own_lines(&lines);
    let drop=own.iter().filter(|(i,o)|*o&&matches!(name_of(&lines[*i]),"DTSTART"|"DTEND"|"DURATION"|"DTSTAMP"|"LAST-MODIFIED"|"SEQUENCE")).map(|(i,_)|*i).collect::<HashSet<_>>();
    let old=|name:&str|drop.iter().map(|i|&lines[*i]).find(|l|name_of(l)==name);
    let start=old("DTSTART").context("event start")?;
    let zone=start.split(':').next().unwrap_or("").split(';').find_map(|p|p.strip_prefix("TZID=")).map(|z|z.trim_matches('"').to_owned());
    let write=|name:&str,t:DateTime<Utc>|->Result<String>{
        // An all-day event starts at midnight where the owner is, see event_time.
        if e.all_day{return Ok(format!("{name};VALUE=DATE:{}",t.with_timezone(&chrono_tz::Europe::Rome).format("%Y%m%d")))}
        Ok(match &zone{Some(z)=>format!("{name};TZID={z}:{}",t.with_timezone(&z.parse::<chrono_tz::Tz>()?).format("%Y%m%dT%H%M%S")),None=>format!("{name}:{}",stamp(t))})
    };
    let sequence=old("SEQUENCE").and_then(|l|l.split_once(':')).and_then(|(_,v)|v.trim().parse::<u32>().ok()).unwrap_or(0)+1;
    let mut out=Vec::new();
    for (i,l) in lines.iter().enumerate(){
        if drop.contains(&i){continue}
        if l=="END:VEVENT"{out.extend([write("DTSTART",from)?,write("DTEND",to)?,format!("DTSTAMP:{}",stamp(now)),format!("LAST-MODIFIED:{}",stamp(now)),format!("SEQUENCE:{sequence}")]);}
        out.push(l.clone());
    }
    Ok(out.iter().map(|l|crate::workspace::fold(l)).collect::<Vec<_>>().join("\r\n")+"\r\n")
}
async fn fetch(c:&Calendar,url:&str)->Result<Kept>{
    let url=safe_apple(&Url::parse("https://caldav.icloud.com/")?,url)?;
    // Only what is inside a calendar the owner chose.
    ensure!(selected(c).await?.values().any(|u|url.as_str().starts_with(u.as_str())&&url.as_str().len()>u.len()),"event outside the selected calendars");
    let (u,p)=apple_credentials()?;
    let r=c.http.get(url.clone()).basic_auth(&u,Some(&p)).send().await?;
    ensure!(!matches!(r.status().as_u16(),404|410),"event changed");ensure!(r.status().as_u16()==200,"Apple event unavailable");
    let etag=r.headers().get(header::ETAG).and_then(|v|v.to_str().ok()).filter(|v|v.starts_with('"')&&v.len()<=512).context("event version missing")?.to_owned();
    kept(url.as_str(),&etag,String::from_utf8(limited(r,MAX).await?)?)
}
/// The event Ghost has read under this id, as it is now.
pub(crate) async fn find(c:&Calendar,id:&str)->Result<Kept>{
    let url=c.shown.lock().await.get(id).cloned().context("event unknown")?;fetch(c,&url).await
}
/// Moves or deletes one event the owner has just confirmed. `plan` is what was shown.
pub(crate) async fn change(s:&App,plan:&Value)->Result<&'static str>{
    ensure!(crate::plugins::owner_may_book(&s.store),"native calendar writes disabled");
    let key=format!("calendar-change:{}",plan["id"].as_str().filter(|v|!v.is_empty()&&v.len()<=128).context("change ID required")?);
    let _guard=BOOK_LOCK.lock().await;
    let e=fetch(&s.calendar,plan["url"].as_str().context("event required")?).await?;
    ensure!(plan["etag"]==json!(e.etag),"event changed");
    let time=|k:&str|->Result<DateTime<Utc>>{Ok(DateTime::parse_from_rfc3339(plan[k].as_str().context("event time")?)?.with_timezone(&Utc))};
    let body=match plan["kind"].as_str(){Some("move")=>Some(moved(&e,time("from")?,time("to")?,Utc::now())?),Some("delete")=>None,_=>bail!("invalid change")};
    let (u,p)=apple_credentials()?;
    ensure!(s.store.claim_bound(&key,&crate::store::fingerprint("icloud_change",plan))?,"change already used");
    let request=match body{Some(ics)=>s.calendar.http.put(&e.url).header("Content-Type","text/calendar; charset=utf-8").body(ics),None=>s.calendar.http.delete(&e.url)};
    // If-Match: a version the owner has not seen is never overwritten.
    let r=request.basic_auth(&u,Some(&p)).header("If-Match",&e.etag).send().await;
    let state=match r{Ok(r) if r.status().is_success()=>"accepted",Ok(r) if matches!(r.status().as_u16(),404|410|412)=>"changed",Ok(r) if matches!(r.status().as_u16(),401|403|405|507)=>"failed",_=>"unknown_no_retry"};
    s.store.finish(&key,state,"")?;*s.calendar.agenda.lock().await=None;Ok(state)
}
async fn apple_status(c:&Calendar)->Value{
    let a=c.apple.lock().await;let configured=apple_credentials().is_ok();let m=collections(c,&a).ok().filter(|_|configured);let ids=m.as_ref().map(|m|m.keys().cloned().collect::<Vec<_>>()).unwrap_or_default();
    let writes=crate::plugins::may_book(&c.store)&&m.is_some();
    let last=a.last_probe.as_ref().filter(|(t,k,_)|t.elapsed()<Duration::from_secs(86400)&&*k==ids).map(|(_,_,v)|v.clone());
    json!({"configured":m.is_some(),"credentials_present":configured,"calendar_ids":ids,"calendar_count":ids.len(),"auto_discover":auto_discover(),"live_verified":last.as_ref().is_some_and(|v|v["live_verified"]==true),"last_probe":last,"writes":writes,"native_write_targets_configured":writes})
}
fn probe_error_code(error:&anyhow::Error)->&'static str{
    // Do not return provider bodies, event fields, URLs or credentials.
    match error.to_string().as_str(){
        "response limit"=>"response_limit",
        "Apple REPORT failed"=>"freebusy_http_failure",
        "Apple calendar query failed"=>"calendar_query_http_failure",
        "missing expanded schedule"|"empty schedule"=>"missing_schedule",
        "calendar resource failed"=>"calendar_resource_failure",
        "ambiguous time"|"timezone required"=>"timezone_resolution",
        "unsupported event component"|"unexpected event nesting"=>"unsupported_component",
        "unsupported frequency"|"unsupported EXRULE"|"unsupported range override"|"unsupported recurrence date"=>"unsupported_recurrence",
        "recurrence limit"|"recurrence complexity"|"recurrence horizon"|"recurrence count limit"|"busy interval limit"|"period limit"=>"recurrence_limit",
        _=>"transport_or_parse_failure",
    }
}
async fn probe(c:&Calendar)->Result<Value>{
    let mut a=c.apple.lock().await;
    if collections(c,&a).is_err()&&auto_discover(){refresh_apple(c,&mut a).await?;}
    let urls=collections(c,&a)?;let ids=urls.keys().cloned().collect::<Vec<_>>();let (u,p)=apple_credentials()?;
    let start=Utc::now();let end=start+CD::days(1);
    let res=futures_util::future::join_all(urls.values().map(|url|report(c,&u,&p,url,start,end))).await;
    let ok=res.iter().all(Result::is_ok);
    let per_calendar=ids.iter().zip(res.iter()).map(|(alias,result)|match result{Ok(method)=>json!({"alias":alias,"method":method,"verified":true}),Err(error)=>json!({"alias":alias,"verified":false,"error_code":probe_error_code(error)})}).collect::<Vec<_>>();
    let v=json!({"configured":true,"live_verified":ok,"calendar_count":ids.len(),"checked_at":Utc::now().to_rfc3339(),"writes":false,"status":if ok{"verified"}else{"unavailable"},"provider_methods":res.iter().map(|r|r.as_ref().copied().unwrap_or("unavailable")).collect::<Vec<_>>(),"calendar_results":per_calendar});
    a.last_probe=Some((Instant::now(),ids,v.clone()));Ok(v)
}
fn google_cfg()->Result<(String,String,Url)>{
    let (id,secret)=crate::credentials::pair("GOOGLE_OAUTH")?;
    let redirect=Url::parse(&std::env::var("V12_GOOGLE_OAUTH_REDIRECT_URI").context("native callback URL must be configured")?)?;
    ensure!(!id.is_empty()&&!secret.is_empty()&&redirect.scheme()=="https"&&redirect.username().is_empty()&&redirect.password().is_none()&&redirect.query().is_none()&&redirect.fragment().is_none()&&redirect.path()=="/oauth/google/callback","invalid native OAuth configuration");
    Ok((id,secret,redirect))
}
#[derive(QueryableByName)]struct GoogleConsentRow{#[diesel(sql_type=Text)]body:String}
fn saved_consent(st:&Store)->Result<Option<Value>>{
 let mut c=st.read()?;let row=sql_query("SELECT body FROM v18_google_consent WHERE id=1").load::<GoogleConsentRow>(&mut *c)?.pop();
 row.map(|r|serde_json::from_str::<Value>(&r.body).map_err(Into::into)).transpose()
}
fn store_consent(st:&Store,body:&Value)->Result<()>{
 ensure!(body.is_null()||body["encrypted"]==1&&body["ciphertext"].is_string()&&body.to_string().len()<=64_000,"encrypted consent required");
 let mut c=st.0.lock()?;sql_query("INSERT INTO v18_google_consent(id,body) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET body=excluded.body").bind::<Text,_>(body.to_string()).execute(&mut *c)?;Ok(())
}
fn token(c:&Calendar,id:&str)->Option<Value>{
 // A null SQLite row is a durable disconnect marker: never revive a stale file.
 let saved=saved_consent(&c.store).ok()?;let legacy=saved.is_none();
 let raw=if let Some(v)=saved{v}else{
  let path=c.tokenfile();let metadata=fs::symlink_metadata(&path).ok()?;if !metadata.is_file()||metadata.len()>64_000{return None}
  serde_json::from_slice(&fs::read(path).ok()?).ok()?
 };
 let rev=crate::credentials::revision("GOOGLE_OAUTH");
 let mut v=if raw["encrypted"]==1{let v=crate::credentials::reveal_google_token(&raw).ok()?;if v["credential_revision"]!=rev{return None}v}else{if !legacy||rev!=0{return None}raw};
 if !valid_grant(&v)||v["client_id"]!=id||!v["refresh_token"].as_str().is_some_and(|s|!s.is_empty()&&s.len()<=16000){return None}
 if legacy{
  v["credential_revision"]=json!(rev);
  // Never import plaintext into SQLite. A missing vault requires renewed consent.
  let encrypted=crate::credentials::protect_google_token(&v).ok()?;
  store_consent(&c.store,&encrypted).ok()?;
  let _=fs::remove_file(c.tokenfile());
 }
 Some(v)
}
async fn google_refresh(c:&Calendar,refresh:&str)->Result<String>{
    let (id,secret,_)=google_cfg()?;
    let r=c.http.post("https://oauth2.googleapis.com/token").form(&[("client_id",id.as_str()),("client_secret",secret.as_str()),("refresh_token",refresh),("grant_type","refresh_token")]).send().await?;
    ensure!(r.status().is_success(),"Google refresh failed");let v:Value=serde_json::from_slice(&limited(r,32_000).await?)?;
    Ok(v["access_token"].as_str().context("missing access token")?.to_owned())
}
impl Calendar{
    /// The refresh token, only while the owner's consent covers mail.
    pub(crate) async fn mail_grant(&self)->Result<String>{
        let _guard=self.oauth.lock().await;let (id,_,_)=google_cfg()?;
        let v=token(self,&id).filter(|v|granted(v,MAIL_SCOPE)).context("Gmail consent required")?;
        Ok(v["refresh_token"].as_str().context("missing refresh token")?.to_owned())
    }
    pub(crate) async fn google_access(&self,grant:&str)->Result<String>{google_refresh(self,grant).await}
}
async fn google_call_context(c:&Calendar,v:&Value,a:DateTime<Utc>,b:DateTime<Utc>)->Result<Value>{
    let _guard=c.oauth.lock().await;
    let (id,_,_)=google_cfg()?;let stored=token(c,&id).filter(|v|granted(v,SCOPE)).context("Google Calendar consent required")?;
    let refresh=stored["refresh_token"].as_str().context("missing refresh token")?;
    let aliases=v["calendar_ids"].as_array().context("calendar IDs required")?;
    ensure!((1..=5).contains(&aliases.len()),"calendar count");
    // Only the owner-configured IDs (or primary) may be queried, never an arbitrary calendar.
    let revision=crate::credentials::revision("GOOGLE_OAUTH");
    let allowed=google_selected_ids()?;
    let allow=allowed.iter().map(String::as_str).collect::<HashSet<_>>();
    let mut ids=Vec::new();for alias in aliases{let id=alias.as_str().context("invalid ID")?;ensure!(allow.contains(id)&&!ids.contains(&id),"calendar not selected");ids.push(id);}
    let access=google_refresh(c,refresh).await?;
    let r=c.http.post("https://www.googleapis.com/calendar/v3/freeBusy").bearer_auth(&access).json(&json!({"timeMin":a.to_rfc3339(),"timeMax":b.to_rfc3339(),"items":ids.iter().map(|id|json!({"id":id})).collect::<Vec<_>>()})).send().await?;
    ensure!(r.status().is_success(),"Google freebusy unavailable");let result:Value=serde_json::from_slice(&limited(r,MAX).await?)?;
    let mut busy=Vec::new();
    for id in ids{let row=result["calendars"].get(id).context("calendar missing")?;ensure!(row["errors"].as_array().is_none_or(Vec::is_empty),"calendar unavailable");for period in row["busy"].as_array().context("busy periods missing")?{
        let x=DateTime::parse_from_rfc3339(period["start"].as_str().context("start missing")?)?.with_timezone(&Utc);
        let y=DateTime::parse_from_rfc3339(period["end"].as_str().context("end missing")?)?.with_timezone(&Utc);
        ensure!(y>x,"invalid period");if x<b&&y>a{busy.push((x.max(a),y.min(b)));}ensure!(busy.len()<=1000,"period limit");
    }}
    let merged=merge(busy);
    ensure!(merged.len()<=100,"period limit");
    ensure!(crate::credentials::revision("GOOGLE_OAUTH")==revision&&google_selected_ids()?==allowed,"calendar consent or selected scope changed");
    Ok(json!({"label":"owner-authorized calendar availability","provider":"google","start":a.to_rfc3339(),"end":b.to_rfc3339(),"busy":merged.iter().map(|(x,y)|json!({"start":x.to_rfc3339(),"end":y.to_rfc3339()})).collect::<Vec<_>>(),"expires_at":(Utc::now()+CD::minutes(10)).to_rfc3339(),"event_details_shared":false}))
}
async fn google_status(c:&Calendar)->Value{
    let _guard=c.oauth.lock().await;
    match google_cfg(){Ok((id,_,redirect))=>{let v=token(c,&id).unwrap_or(Value::Null);json!({"configured":true,"connected":granted(&v,SCOPE),"mail":granted(&v,MAIL_SCOPE),"mail_failing":c.unread.failing(),"scope":SCOPE,"redirect_uri":redirect.as_str(),"writes":false,"provider_verified":false})},Err(_)=>json!({"configured":false,"connected":false,"mail":false,"scope":SCOPE,"writes":false,"status":"native_callback_configuration_required"})}
}
async fn google_begin(c:&Calendar)->Result<Value>{
    let mut o=c.oauth.lock().await;let (id,_,redirect)=google_cfg()?;let nonce=URL_SAFE_NO_PAD.encode(rand::random::<[u8;32]>());let verifier=URL_SAFE_NO_PAD.encode(rand::random::<[u8;64]>());let challenge=URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    o.generation+=1;
    o.pending=Some(Pending{hash:Sha256::digest(nonce.as_bytes()).into(),verifier,expires:Instant::now()+Duration::from_secs(600),redirect:redirect.to_string(),generation:o.generation,credential_revision:crate::credentials::revision("GOOGLE_OAUTH"),client_id:id.clone()});
    let mut auth=Url::parse("https://accounts.google.com/o/oauth2/v2/auth")?;
    auth.query_pairs_mut().extend_pairs([("client_id",id.as_str()),("redirect_uri",redirect.as_str()),("response_type","code"),("scope",&format!("{SCOPE} {MAIL_SCOPE}")),("access_type","offline"),("prompt","consent"),("state",&nonce),("code_challenge",&challenge),("code_challenge_method","S256")]);
    Ok(json!({"status":"consent_required","authorization_url":auth.as_str(),"expires_in":600,"scope":format!("{SCOPE} {MAIL_SCOPE}")}))
}
#[derive(Deserialize)]struct Callback{state:Option<String>,code:Option<String>,error:Option<String>}
async fn finish(c:&Calendar,q:Callback)->Result<()>{
    ensure!(q.error.is_none(),"consent declined");let nonce=q.state.context("state required")?;let code=q.code.context("code required")?;
    ensure!(nonce.len()<=128&&!code.is_empty()&&code.len()<=4096,"invalid callback");
    let pending={let mut o=c.oauth.lock().await;let p=o.pending.as_ref().context("no pending consent")?;let digest:[u8;32]=Sha256::digest(nonce.as_bytes()).into();use subtle::ConstantTimeEq;ensure!(bool::from(digest.ct_eq(&p.hash))&&p.expires>Instant::now(),"invalid state");o.pending.take().unwrap()};
    let (id,secret,redirect)=google_cfg()?;ensure!(redirect.as_str()==pending.redirect&&id==pending.client_id&&crate::credentials::revision("GOOGLE_OAUTH")==pending.credential_revision,"OAuth configuration changed");
    let r=c.http.post("https://oauth2.googleapis.com/token").form(&[("code",code.as_str()),("client_id",id.as_str()),("client_secret",secret.as_str()),("redirect_uri",redirect.as_str()),("grant_type","authorization_code"),("code_verifier",pending.verifier.as_str())]).send().await?;
    ensure!(r.status().is_success(),"token exchange failed");let v:Value=serde_json::from_slice(&limited(r,32_000).await?)?;
    ensure!(valid_grant(&v),"wrong consent scope");
    let refresh=v["refresh_token"].as_str().filter(|v|!v.is_empty()&&v.len()<=16000).context("refresh token missing")?;
    let o=c.oauth.lock().await;ensure!(pending.generation==o.generation&&crate::credentials::revision("GOOGLE_OAUTH")==pending.credential_revision,"consent cancelled");
    let encrypted=crate::credentials::protect_google_token(&json!({"refresh_token":refresh,"scope":v["scope"],"client_id":id,"credential_revision":pending.credential_revision}))?;
    store_consent(&c.store,&encrypted)?;let _=fs::remove_file(c.tokenfile());Ok(())
}
async fn callback(State(s):State<Arc<App>>,Query(q):Query<Callback>)->Response{
    let ok=finish(&s.calendar,q).await.is_ok();
    (if ok{StatusCode::OK}else{StatusCode::BAD_REQUEST},[(header::CACHE_CONTROL,"no-store"),(header::REFERRER_POLICY,"no-referrer"),(header::CONTENT_TYPE,"text/plain; charset=utf-8")],if ok{"Google collegato. Puoi chiudere questa pagina."}else{"Autorizzazione non completata. Avvia un nuovo consenso da Ghost."}).into_response()
}
pub fn routes(s:Arc<App>)->Router{Router::new().route("/oauth/google/callback",get(callback)).with_state(s)}
/// Restore read-only availability after restart using existing explicit
/// provider configuration. Never enables writes or expands calendar selection.
pub async fn availability_worker(s:Arc<App>){
    use crate::guardian::Outcome;
    loop{
        if !s.client_running.load(std::sync::atomic::Ordering::Acquire){return}
        s.guardian.begin("calendar_availability");
        let outcome=if apple_credentials().is_err()||
            (!auto_discover()&&std::env::var("ICLOUD_CALENDAR_COLLECTIONS").unwrap_or_default().is_empty()){
            Outcome::Skipped
        }else{
            let result=tokio::time::timeout(Duration::from_secs(40),probe(&s.calendar)).await;
            match result{
                Ok(Ok(v)) if v["live_verified"]==true=>Outcome::Healthy,
                _=>{
                    // A temporary REPORT or discovery failure does not invalidate the
                    // owner-approved URL mapping. A stale credential revision still
                    // fails closed in collections(); a failed probe never proves free time.
                    let mut a=s.calendar.apple.lock().await;
                    a.last_probe=None;
                    if auto_discover()&&crate::credentials::dashboard_managed("ICLOUD_CALENDAR"){
                        // Only refresh already-selected aliases. Keep the prior mapping
                        // if discovery is incomplete, so the next REPORT can recover.
                        let _=tokio::time::timeout(Duration::from_secs(22),refresh_apple(&s.calendar,&mut a)).await;
                    }
                    Outcome::Failed
                }
            }
        };
        let delay=s.guardian.finish("calendar_availability",outcome);
        crate::events::publish("integrations");
        tokio::time::sleep(delay).await;
    }
}

pub async fn invoke(s:Arc<App>,n:&str,_a:Value)->Result<Value>{
    let c=&s.calendar;
    match n{
        "icloud_calendar_discover"=>{let _a=c.apple.lock().await;let r=tokio::time::timeout(Duration::from_secs(20),discover(c)).await??;Ok(json!({"status":if r.is_empty(){"no_calendars"}else{"discovered"},"calendars":r,"events_read":false}))}
        "icloud_calendar_status"=>Ok(apple_status(c).await),
        "icloud_calendar_probe"=>match tokio::time::timeout(Duration::from_secs(40),probe(c)).await{Ok(Ok(v))=>Ok(v),_=>{c.apple.lock().await.last_probe=None;Ok(json!({"status":"unavailable","configured":apple_status(c).await["configured"],"live_verified":false,"writes":false}))}},
        "google_calendar_status"=>Ok(google_status(c).await),
        "google_calendar_connect"=>google_begin(c).await,
        "google_calendar_disconnect"=>{let mut o=c.oauth.lock().await;o.generation+=1;o.pending=None;store_consent(&c.store,&Value::Null)?;match fs::remove_file(c.tokenfile()){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},Err(e)=>return Err(e.into())};Ok(json!({"connected":false,"provider_revoked":false,"events_modified":false}))}
        _=>bail!("unsupported calendar tool")
    }
}
#[cfg(test)]mod tests{use super::*;
#[test]fn safe_locations(){let b=Url::parse("https://caldav.icloud.com/").unwrap();assert!(safe_apple(&b,"https://p177-caldav.icloud.com/a/").is_ok());for x in ["https://caldav.icloud.com.evil.test/","https://user@caldav.icloud.com/","http://caldav.icloud.com/","https://caldav.icloud.com:8443/"]{assert!(safe_apple(&b,x).is_err());}}
#[test]fn strict_freebusy(){let a=parse_utc("20261201T090000Z").unwrap();let b=a+CD::hours(1);assert!(freebusy("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VFREEBUSY\r\nUID:test\r\nDTSTAMP:20261201T080000Z\r\nFREEBUSY:20261201T090000Z/PT30M\r\nEND:VFREEBUSY\r\nEND:VCALENDAR\r\n",a,b).is_ok());assert!(freebusy("BEGIN:VCALENDAR\nBEGIN:VFREEBUSY\nEND:VFREEBUSY\nEND:VCALENDAR",a,b).is_err());assert!(schedule("BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20261201T090000Z\nRRULE:FREQ=DAILY\nEND:VEVENT\nEND:VCALENDAR").is_err());}
}

#[cfg(test)]mod booking_tests{use super::*;#[test]fn overlapping_periods(){let a=parse_utc("20261201T090000Z").unwrap();let b=a+CD::hours(2);let p=freebusy_periods("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VFREEBUSY\r\nUID:test\r\nDTSTAMP:20261201T080000Z\r\nFREEBUSY:20261201T100000Z/PT30M\r\nFREEBUSY;FBTYPE=FREE:20261201T090000Z/PT30M\r\nEND:VFREEBUSY\r\nEND:VCALENDAR\r\n",a,b).unwrap();assert_eq!(p.len(),1);assert_eq!(p[0].0,a+CD::hours(1));}#[test]fn transparent_event(){let e="BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20261201T090000Z\nDTEND:20261201T100000Z\nTRANSP:TRANSPARENT\nEND:VEVENT\nEND:VCALENDAR";assert!(schedule_periods(e).unwrap().is_empty());assert_eq!(schedule_periods(&e.replace("TRANSPARENT","OPAQUE")).unwrap().len(),1);}}

#[cfg(test)]mod recurrence_tests{use super::*;#[test]fn weekly_with_exception(){let a=parse_utc("20261201T000000Z").unwrap();let b=a+CD::days(15);let input="BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:fixture\nDTSTART:20261201T090000Z\nDTEND:20261201T100000Z\nRRULE:FREQ=WEEKLY;COUNT=3\nEXDATE:20261208T090000Z\nEND:VEVENT\nEND:VCALENDAR";let result=recurring_periods(input,a,b).unwrap();assert_eq!(result.len(),2);}}

#[cfg(test)]mod probe_error_tests{use super::*;#[test]fn diagnostic_redacts_unknown_provider_content(){assert_eq!(probe_error_code(&anyhow::anyhow!("response limit")),"response_limit");assert_eq!(probe_error_code(&anyhow::anyhow!("private provider response")),"transport_or_parse_failure");}}

#[cfg(test)]mod alarm_tests{use super::*;#[test]fn alarm_does_not_change_busy_time(){let s="BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20261202T090000Z\nDTEND:20261202T100000Z\nBEGIN:VALARM\nTRIGGER:-PT15M\nACTION:DISPLAY\nEND:VALARM\nEND:VEVENT\nEND:VCALENDAR";assert_eq!(schedule_periods(s).unwrap().len(),1);assert!(without_alarms(&s.replace("END:VALARM","BEGIN:VALARM")).is_err());}}

#[cfg(test)]mod day_summary_tests{use super::*;
#[test]fn ordinary_schedule_questions(){assert!(lesson_title("Lezione di economia"));assert!(!lesson_title("Visita medica"));}
}

#[cfg(test)]mod agenda_intent_tests{use super::*;#[test]fn ranges_are_local_and_bounded(){let d=NaiveDate::from_ymd_opt(2026,12,4).unwrap();assert_eq!(period_dates(d,"tomorrow").unwrap().0,NaiveDate::from_ymd_opt(2026,12,5).unwrap());assert_eq!(period_dates(d,"weekend").unwrap().1,NaiveDate::from_ymd_opt(2026,12,7).unwrap());assert!(period_dates(d,"invalid").is_err());assert_eq!(agenda_period("Hai lezione domani?"),Some("tomorrow"));assert_eq!(agenda_period("Ti va una pizza sabato?"),Some("saturday"));assert_eq!(agenda_period("Sei libero questa settimana?"),Some("this_week"));assert_eq!(agenda_period("Ti ricordi che esame ho domani?"),None);assert_eq!(agenda_period("Domani ho un esame"),None);}}


pub async fn verify_credentials(c:&Calendar,user:&str,password:&str)->Result<Value>{let rows=tokio::time::timeout(Duration::from_secs(30),discover_with(c,user,password)).await??;ensure!(!rows.is_empty(),"no calendars found");Ok(json!({"verified":true,"calendars_discovered":rows.len(),"external_actions_executed":false,"selection_required":rows.len()>5}))}
pub async fn save_apple_config(s:&App,value:Option<&str>,rev:i64,owner:&crate::dashboard::OwnerSession<'_>)->Result<Value>{let mut a=s.calendar.apple.lock().await;let result=crate::credentials::save(&s.store,"ICLOUD_CALENDAR",value,rev,owner)?;*a=Apple::default();Ok(result)}

pub fn verify_google_config()->Result<Value>{
 let redirect=Url::parse(&std::env::var("V12_GOOGLE_OAUTH_REDIRECT_URI").context("native callback URL must be configured")?)?;
 ensure!(redirect.scheme()=="https"&&redirect.username().is_empty()&&redirect.password().is_none()&&redirect.query().is_none()&&redirect.fragment().is_none()&&redirect.path()=="/oauth/google/callback","invalid native OAuth callback");
 Ok(json!({"verified":false,"format_valid":true,"oauth_consent_required":true,"redirect_uri":redirect.as_str()}))
}
pub async fn save_google_config(s:&App,value:Option<&str>,rev:i64,owner:&crate::dashboard::OwnerSession<'_>)->Result<Value>{
 let mut o=s.calendar.oauth.lock().await;
 let result=crate::credentials::save(&s.store,"GOOGLE_OAUTH",value,rev,owner)?;
 o.generation+=1;o.pending=None;
 // Previously issued tokens are revision-bound and unusable after rotation
 // even if the local encrypted file cannot immediately be removed.
 store_consent(&s.store,&Value::Null)?;
 let removed=match fs::remove_file(s.calendar.tokenfile()){Ok(())=>true,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>true,Err(_)=>false};
 let mut result=result;result["previous_local_token_removed"]=json!(removed);result["provider_revoked"]=json!(false);Ok(result)
}

#[cfg(test)]mod v18_selection_tests{use super::*;
#[test]fn selects_only_explicit_discovered_aliases(){
 let rows=(0..7).map(|i|json!({"alias":format!("cal_{i:012x}"),"display_name":"fixture","collection_url":format!("https://caldav.icloud.com/c{i}/")})).collect::<Vec<_>>();
 let ids=vec!["cal_000000000001".to_owned(),"cal_000000000006".to_owned()];
 let (urls,names)=select_discovered(&rows,&ids).unwrap();assert_eq!(urls.len(),2);assert_eq!(names.len(),2);assert!(!urls.contains_key("cal_000000000000"));
 assert!(select_discovered(&rows,&[ids[0].clone(),ids[0].clone()]).is_err());assert!(select_discovered(&rows,&["cal_000000000009".into()]).is_err());assert!(select_discovered(&rows,&[]).is_err());assert!(select_discovered(&rows,&(0..6).map(|i|format!("cal_{i:012x}")).collect::<Vec<_>>()).is_err());
 let mut bad=rows.clone();bad[1]["collection_url"]=json!("https://evil.invalid/c/");assert!(select_discovered(&bad,&ids).is_err());
}
}

#[cfg(test)]mod v18_selection_db_tests{use super::*;
#[test]fn selection_is_in_snapshot_database(){
 let mut conn=SqliteConnection::establish(":memory:").unwrap();init(&mut conn).unwrap();
 assert!(selection_db_read(&mut conn).unwrap().is_none());
 let s=AppleSelection{revision:1,credential_revision:2,aliases:vec!["cal_000000000001".into()]};
 sql_query("INSERT INTO v18_apple_selection(id,body) VALUES(1,?)").bind::<Text,_>(serde_json::to_string(&s).unwrap()).execute(&mut conn).unwrap();
 let stored=selection_db_read(&mut conn).unwrap().unwrap();assert_eq!(stored.revision,1);assert_eq!(stored.credential_revision,2);assert_eq!(stored.aliases,s.aliases);
 sql_query("UPDATE v18_apple_selection SET body='invalid' WHERE id=1").execute(&mut conn).unwrap();assert!(selection_db_read(&mut conn).is_err());
}}


#[cfg(test)]mod v18_google_consent_tests{use super::*;
#[test]fn a_partial_grant_opens_only_what_was_granted(){
 let both=json!({"scope":format!("{MAIL_SCOPE} {SCOPE}")});assert!(valid_grant(&both)&&granted(&both,SCOPE)&&granted(&both,MAIL_SCOPE));
 let one=json!({"scope":SCOPE});assert!(valid_grant(&one)&&!granted(&one,MAIL_SCOPE));
 for s in ["","https://mail.google.com/"]{assert!(!valid_grant(&json!({"scope":s})));}
 assert!(!valid_grant(&json!({"scope":format!("{MAIL_SCOPE} https://mail.google.com/")}))&&!valid_grant(&Value::Null));
}
#[test]fn encrypted_record_and_disconnect_survive_reopen(){let dir=tempfile::tempdir().unwrap();let path=dir.path().join("test.db");{let st=Store::open(&path).unwrap();assert!(saved_consent(&st).unwrap().is_none());assert!(store_consent(&st,&json!({"refresh_token":"fixture"})).is_err());store_consent(&st,&json!({"encrypted":1,"ciphertext":"fixture-sealed","slot":"fixture"})).unwrap();}let st=Store::open(&path).unwrap();assert_eq!(saved_consent(&st).unwrap().unwrap()["ciphertext"],"fixture-sealed");store_consent(&st,&Value::Null).unwrap();drop(st);let st=Store::open(&path).unwrap();assert_eq!(saved_consent(&st).unwrap(),Some(Value::Null));}}

#[cfg(test)]mod place_tests{use super::*;
 #[test]fn places_reach_the_owner_and_nobody_else(){
  let a=parse_utc("20261228T000000Z").unwrap();
  let body=r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/x</d:href><d:propstat><d:prop><c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VEVENT
UID:a
DTSTART:20261228T090000Z
DTEND:20261228T100000Z
SUMMARY:Dentista
LOCATION;ALTREP="http://example.com/a":Via Roma 1\, Milano
END:VEVENT
END:VCALENDAR</c:calendar-data></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;
  let v=titled_events(body,a,a+CD::days(1)).unwrap();assert_eq!((v[0].2.as_str(),v[0].3.as_str()),("Dentista","Via Roma 1, Milano"));
  let shown=without_places(json!({"complete":true,"events":[{"title":"Dentista","from":"2026-12-28 10:00","to":"2026-12-28 11:00","place":"Via Roma 1"}]}));
  assert!(!shown.to_string().contains("Via Roma")&&shown.to_string().contains("Dentista"));
  assert_eq!(titles_between(&shown,"2026-12-28 10:30","2026-12-28 12:00"),"«Dentista»");assert_eq!(titles_between(&shown,"2026-12-28 11:00","2026-12-28 12:00"),"");
 }
 #[test]fn an_exported_event_keeps_its_place_and_an_empty_one_is_left_out(){
  let ics=|place:&str|crate::workspace::meeting(&json!({"record_id":"a","updated_ms":1,"data":{"title":"Dentista","start":"2026-12-28T10:00:00+01:00","end":"2026-12-28T11:00:00+01:00","state":"confirmed","place":place}})).unwrap()["ics"].as_str().unwrap().to_owned();
  assert!(ics("Via Roma 1, Milano").contains("LOCATION:Via Roma 1\\, Milano\r\n")&&!ics("").contains("LOCATION"));
 }
}
#[cfg(test)]mod owner_agenda_tests{use super::*;
 #[test]fn titles_times_and_odd_events(){
  let body=r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/x.ics</d:href><d:propstat><d:prop><c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
BEGIN:VEVENT
UID:a
DTSTART:20261228T090000Z
DTEND:20261228T100000Z
SUMMARY:Dentista\, controllo
END:VEVENT
BEGIN:VEVENT
UID:b
DTSTART:broken
SUMMARY:Rotto
END:VEVENT
END:VCALENDAR
</c:calendar-data></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;
  let a=Utc.with_ymd_and_hms(2026,12,28,0,0,0).unwrap();
  let v=titled_events(body,a,a+CD::days(1)).unwrap();assert_eq!(v.len(),1);assert_eq!(v[0].2,"Dentista, controllo");assert!(titled_events(body,a+CD::days(2),a+CD::days(3)).unwrap().is_empty());
 }
}

#[cfg(test)]mod plugin_tests{use super::*;
 #[test]fn two_calendars_make_one_answer(){
  let row=|p:&str,busy:Value|json!({"label":"owner-authorized calendar availability","provider":p,"busy":busy,"event_details_shared":false});
  let v=combine(vec![row("icloud",json!([{"start":"2026-12-28T10:00:00+00:00","end":"2026-12-28T11:00:00+00:00"}])),row("google",json!([{"start":"2026-12-28T08:00:00Z","end":"2026-12-28T09:00:00Z"},{"start":"2026-12-28T11:30:00+01:00","end":"2026-12-28T13:00:00+01:00"}]))]).unwrap();
  assert_eq!(v["busy"],json!([{"start":"2026-12-28T08:00:00+00:00","end":"2026-12-28T09:00:00+00:00"},{"start":"2026-12-28T10:00:00+00:00","end":"2026-12-28T12:00:00+00:00"}]));
  assert!(v.get("provider").is_none());assert!(combine(vec![]).is_err());assert!(combine(vec![row("google",json!([{"start":"boh"}]))]).is_err());
 }
 #[test]fn titles_reach_a_contact_only_when_they_were_asked_for(){
  let all=json!({"complete":true,"events":[{"title":"Dentista","from":"2026-12-28 09:00","to":"2026-12-28 10:00"},{"title":"Cena","from":"2026-12-29 20:00","to":"2026-12-29 23:00"},{"title":"Festa","from":"2026-12-27 22:00","to":"2026-12-28 01:00"}]});
  let mut v=json!({"verified":true,"busy":true,"date":"2026-12-28","end_date_exclusive":"2026-12-29"});
  assert!(!shareable_day(&v).to_string().contains("appointments"));
  v["events"]=on_days(&all,"2026-12-28","2026-12-29");
  let t=shareable_day(&v).to_string();assert!(t.contains("Dentista")&&t.contains("Festa")&&!t.contains("Cena"));
  assert!(!reply_day(&v,true).to_string().contains("Dentista"));
 }
}

#[cfg(test)]mod change_tests{use super::*;
 fn file(event:&str)->String{format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:Europe/Rome\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:a\r\n{event}SUMMARY:Dentista\\, controllo\r\nBEGIN:VALARM\r\nTRIGGER:-PT15M\r\nDURATION:PT5M\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n")}
 fn at(v:&str)->DateTime<Utc>{parse_utc(v).unwrap()}
 #[test]fn only_the_time_changes(){
  let e=kept("u","\"1\"",file("DTSTART;TZID=Europe/Rome:20270108T150000\r\nDTEND;TZID=Europe/Rome:20270108T160000\r\nSEQUENCE:2\r\nX-NOTE:resta\r\n")).unwrap();
  assert_eq!((e.title.as_str(),e.from,e.to,e.all_day),("Dentista, controllo",at("20270108T140000Z"),at("20270108T150000Z"),false));
  let v=moved(&e,at("20270709T080000Z"),at("20270709T093000Z"),at("20270101T000000Z")).unwrap();
  for x in ["DTSTART;TZID=Europe/Rome:20270709T100000\r\n","DTEND;TZID=Europe/Rome:20270709T113000\r\n","SEQUENCE:3\r\n","X-NOTE:resta\r\n","UID:a\r\n","TRIGGER:-PT15M\r\nDURATION:PT5M\r\n","DTSTART:19701025T030000\r\n"]{assert!(v.contains(x),"{x} {v}");}
  assert!(!v.contains("20270108"));let again=kept("u","\"2\"",v).unwrap();assert_eq!((again.from,again.to),(at("20270709T080000Z"),at("20270709T093000Z")));
 }
 #[test]fn a_whole_day_stays_a_whole_day(){
  let e=kept("u","\"1\"",file("DTSTART;VALUE=DATE:20270108\r\nDTEND;VALUE=DATE:20270109\r\n")).unwrap();assert!(e.all_day);
  let v=moved(&e,at("20270110T230000Z"),at("20270111T230000Z"),at("20270101T000000Z")).unwrap();
  assert!(v.contains("DTSTART;VALUE=DATE:20270111\r\nDTEND;VALUE=DATE:20270112\r\n"),"{v}");
 }
 #[test]fn a_series_and_an_invitation_are_left_alone(){
  let time="DTSTART:20270108T140000Z\r\nDURATION:PT1H\r\n";
  assert_eq!(kept("u","\"1\"",file(time)).unwrap().to,at("20270108T150000Z"));
  assert_eq!(kept("u","\"1\"",file(&format!("{time}RRULE:FREQ=WEEKLY\r\n"))).err().unwrap().to_string(),"event repeats");
  assert_eq!(kept("u","\"1\"",file(&format!("{time}ATTENDEE:mailto:a@example.test\r\n"))).err().unwrap().to_string(),"event has guests");
 }
 #[test]fn the_id_stays_with_the_owner(){
  let v=without_places(json!({"events":[{"id":event_id("/x.ics",at("20270108T140000Z")),"title":"Dentista"}]}));assert_eq!(v["events"][0],json!({"title":"Dentista"}));
 }
}
