//! Bounded quality checks, shared by production replies and synthetic simulations.
//! These are quality heuristics, not permissions or an independent dispatch path.
use serde_json::Value;
fn normalized(t:&str)->String{
    t.to_lowercase().split(|c:char|!c.is_alphanumeric()).filter(|w|!w.is_empty()).collect::<Vec<_>>().join(" ")
}
fn phrases(t:&str,patterns:&[&str])->bool{
    let t=format!(" {} ",normalized(t));patterns.iter().any(|q|t.contains(&format!(" {} ",q)))
}
pub fn text_parts(x:&Value)->anyhow::Result<Vec<String>>{
    use anyhow::{ensure,Context};
    let text=x["reply"].as_str().context("missing reply")?;
    let parts=if let Some(a)=x["messages"].as_array().filter(|a|!a.is_empty()){
        ensure!((2..=3).contains(&a.len()),"provider_invalid_decision");
        let p=a.iter().map(|v|v.as_str().filter(|s|!s.trim().is_empty()&&s.len()<=500&&!s.contains('\n')).map(str::to_owned).context("provider_invalid_decision")).collect::<anyhow::Result<Vec<_>>>()?;
        ensure!(p.join("\n")==text,"provider_invalid_decision");p
    }else{vec![text.to_owned()]};
    ensure!(!text.trim().is_empty()&&text.len()<=1000,"provider_invalid_decision");
    Ok(parts)
}
pub(crate) fn lower_opening(text:&str)->String{
    // Do not lowercase acronyms, initialisms, URLs, quoted strings, code, or obvious proper names.
    let t=text.trim();let mut chars=t.char_indices();
    let Some((_,first))=chars.next()else{return String::new()};
    if !first.is_uppercase(){return t.to_owned()}
    let end=t.find(|c:char|!c.is_alphabetic()).unwrap_or(t.len());let word=&t[..end];
    if word.chars().skip(1).any(|c|c.is_uppercase())||word.chars().count()==1{return t.to_owned()}
    // Ordinary Italian sentence openers, not an unsafe blanket lowercasing of names.
    let low=word.to_lowercase();
    let ordinary=["ciao","ehi","hey","sì","si","no","ok","okay","va","bene","boh","mah","dai","grande","grazie","prego","certo","esatto","allora","comunque","vabbè","vabbe","ma","però","per","come","che","cosa","quando","dove","quanto","quale","chi","non","ho","hai","abbiamo","sono","sei","ero","era","oggi","domani","ieri","stasera","stamattina","direi","penso","credo","secondo","mi","ti","ci","gli","le","lo","la","il","un","una","uno","questo","questa","quello","quella","anche","in","a","da","con","se","e","o","oppure","infatti","senti","aspetta","figurati","tranquillo","tranquilla","ottimo","perfetto","bello","bella","ah","ahah","ahahah","vediamo","devo","posso","puoi","potrei","potresti","vorrei","dipende","magari","peccato","scusa","complimenti","auguri","buongiorno","buonasera","buonanotte","fatto","d'accordo","capito","capisco","nessun","nessuna","tutto","niente","molto","forse","dovresti","prova","praticamente","effettivamente","purtroppo","ovviamente","sinceramente","naturalmente","sembra","serve","basta","voglio","volevo","stavo","sto","faccio","fai","facciamo","vedi","guarda","dimmi","chiedi","preferisco","preferisci","ricordo","avevi","avevo","potevi","potrebbe","è","é","sarebbe","sarà","andrà","andiamo","arrivo","parto","dovrei","giusto","assolutamente","nemmeno","neanche","almeno","solitamente","sempre","mai","ancora","finalmente","veramente","davvero","stessa","stesso"];
    if ordinary.contains(&low.as_str()){format!("{low}{}",&t[end..])}else{t.to_owned()}
}
pub fn issue(reply:&str,agenda:Option<&Value>,ctx:&Value)->Option<&'static str>{
    // Check first-person promises, not ordinary advice or references to a third party.
    let promise=["ti faccio sapere","ti farò sapere","ti aggiorno","ti aggiornerò","ci aggiorniamo","ti scrivo dopo","ti scriverò","ti richiamo","ti chiamerò","ti avviso dopo","ti avviserò","te lo confermo dopo","te lo faccio sapere","i ll let you know","i will let you know","i ll get back to you","i will get back to you","i ll text you later"];
    if phrases(reply,&promise){return Some("unsupported_followup")}
    if agenda.is_some(){
        if phrases(reply,&["sono libero","sono libera","giornata libera","non ho impegni","non ho nulla da fare","non ho niente da fare","sono disponibile","ci sarò","ci sono sicuramente","i m free","i am free","i ll be there","i will be there"])
            && !phrases(reply,&["impegni segnati","impegni in calendario","non so se sono libero","non so se sono libera","non posso confermare","non ho conferma","non è detto che","non posso dire","non so se sono disponibile"]){
            return Some("unsupported_availability")
        }
    }
    let latest=ctx["messages"][0]["content"].as_str().unwrap_or("");
    let previous=ctx["messages"].as_array().into_iter().flatten().find(|v|v["is_from_me"]==true).and_then(|v|v["content"].as_str()).unwrap_or("");
    let praise=["grande","grandeee","complimenti","congratulazioni","mitico","bravissimo","bravissima","congrats"];
    if ctx["messages"][0]["is_from_me"]==false&&phrases(reply,&praise)&&phrases(previous,&praise)&&phrases(latest,&["finalmente","dopo settimane","dopo mesi","ci voleva","ce l ho fatta","ne è valsa la pena"]){
        return Some("repeated_praise")
    }
    if phrases(reply,&["andrà sicuramente bene","andrà benissimo","vedrai che andrà tutto bene","non preoccuparti andrà tutto bene"])&&phrases(latest,&["ansia","paura","preoccupa","agitato","agitata"]){
        return Some("unsupported_reassurance")
    }
    let norm=normalized(reply);
    if norm.chars().count()>=15&&ctx["messages"].as_array().into_iter().flatten().filter(|v|v["is_from_me"]==true).take(2).any(|v|normalized(v["content"].as_str().unwrap_or(""))==norm){
        return Some("repeated_reply")
    }
    None
}
#[cfg(test)]mod tests{use super::*;use serde_json::json;
 #[test]fn catches_false_promises_without_blocking_ordinary_answers(){
  let ctx=json!({"messages":[{"is_from_me":true,"content":"Grande, finalmente!"}]});
  let agenda=json!({"verified":true,"busy":false});
  assert_eq!(issue("Ti faccio sapere presto",Some(&agenda),&ctx),Some("unsupported_followup"));
  assert_eq!(issue("Oggi ho una giornata libera, tu?",Some(&agenda),&ctx),Some("unsupported_availability"));
  assert_eq!(issue("Non ho impegni segnati, ma non posso confermare.",Some(&agenda),&ctx),None);
  assert_eq!(issue("Oggi ho lezione",Some(&agenda),&ctx),None);
  assert_eq!(issue("Giochi a tennis!",None,&ctx),None);
  assert_eq!(issue("Grande, finalmente!",None,&ctx),Some("repeated_reply"));
 }
}

#[cfg(test)]mod bubble_tests{use super::*;use serde_json::json;
 #[test]fn an_opening_goes_lower_case_and_names_stay(){
    assert_eq!(lower_opening("Ti va bene?"),"ti va bene?");
    assert_eq!(lower_opening("Marco arriva"),"Marco arriva");assert_eq!(lower_opening("HTTP funziona"),"HTTP funziona");
    assert!(text_parts(&json!({"reply":"safe","messages":["different","text"]})).is_err());
 }
}
