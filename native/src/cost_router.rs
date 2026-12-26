//! Admission against the owner's monthly budget, in integer micro-USD.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]pub enum Task{Text,Audio}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]pub struct Budget{pub total:u64,pub ordinary_spent:u64,pub audio_spent:u64,pub audio_reserved:u64}
impl Budget{pub fn admits(self,task:Task,cost:u64)->bool{if self.audio_reserved>self.total{return false}let Some(spent)=self.ordinary_spent.checked_add(self.audio_spent)else{return false};if cost==0{return true}let Some(after)=spent.checked_add(cost)else{return false};if after>self.total{return false}if task==Task::Audio{return true}after<=self.total.saturating_sub(self.audio_reserved.saturating_sub(self.audio_spent))}}
#[cfg(test)]mod tests{use super::*;fn budget()->Budget{Budget{total:1000,ordinary_spent:700,audio_spent:0,audio_reserved:300}}
 #[test]fn audio_reserve(){assert!(!budget().admits(Task::Text,1));assert!(budget().admits(Task::Audio,300));assert!(!budget().admits(Task::Audio,301));assert!(budget().admits(Task::Text,0));}
 #[test]fn overflow_and_invalid_reserve(){assert!(!Budget{total:u64::MAX,ordinary_spent:u64::MAX,audio_spent:1,audio_reserved:0}.admits(Task::Audio,0));assert!(!Budget{total:10,ordinary_spent:0,audio_spent:0,audio_reserved:11}.admits(Task::Text,0));}
}
