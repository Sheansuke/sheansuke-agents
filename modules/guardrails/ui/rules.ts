/** Pure rules of the Guardrails list (modules/guardrails/store.rs checks them again in the engine; these only give early feedback). */
export const MAX_RULE_CHARS=200;
export const MAX_RULES=20;

/** A rule as the engine stores it. `kind` is always "guidance" in v1: the app does not enforce it, it only reaches the model as text. */
export type Rule={id:string;kind:"guidance";text:string;enabled:boolean};
/** What the engine returns for a department or an agent. `departmentRules` is filled for agents (shown read only). */
export type GuardrailsView={rules:Rule[];departmentRules:Rule[];
  /** Enabled rules added to every turn of this owner (an agent's turn also carries its department's). */
  activeRules:number;
  /** Characters those rules add to every turn, header included, as the engine builds the text. */
  chars:number};
/** What is sent when saving: the whole list, in order. */
export type RuleInput={text:string;enabled:boolean};

export type RuleProblem="empty"|"tooLong"|"invalid";
export const countChars=(text:string)=>[...text].length;
/** The text as it will be stored: surrounding blank space dropped. */
export const cleanRule=(text:string)=>text.trim();
/** A rule is one line: any control character (line breaks and tabs included) is refused, like the engine does. */
export function ruleProblem(text:string):RuleProblem|null{
  const clean=cleanRule(text);
  if(!clean)return "empty";
  if(/\p{Cc}/u.test(clean))return "invalid";
  if(countChars(clean)>MAX_RULE_CHARS)return "tooLong";
  return null;
}
/** Pasted text may carry line breaks or tabs: they become single spaces so a paste does not fail. */
export const flattenPaste=(text:string)=>text.replace(/[\r\n\t]+/g," ");

export const toInput=(rules:Pick<Rule,"text"|"enabled">[]):RuleInput[]=>rules.map(({text,enabled})=>({text,enabled}));

/** The list with the rule at `from` moved to `to` (clamped); the same list when nothing moves. */
export function moveRule<T>(list:T[],from:number,to:number):T[]{
  const target=Math.max(0,Math.min(list.length-1,to));
  if(from<0||from>=list.length||from===target)return list;
  const next=list.slice();const [item]=next.splice(from,1);next.splice(target,0,item);
  return next;
}
export const addRule=(list:RuleInput[],text:string):RuleInput[]=>[...list,{text:cleanRule(text),enabled:true}];
export const editRule=(list:RuleInput[],index:number,text:string):RuleInput[]=>list.map((rule,i)=>i===index?{...rule,text:cleanRule(text)}:rule);
export const toggleRule=(list:RuleInput[],index:number):RuleInput[]=>list.map((rule,i)=>i===index?{...rule,enabled:!rule.enabled}:rule);
export const removeRule=(list:RuleInput[],index:number):RuleInput[]=>list.filter((_,i)=>i!==index);
export const canAdd=(list:unknown[])=>list.length<MAX_RULES;

/** A rough token count for the counter: the real cost depends on the provider and its tokenizer, so it is shown only as "≈". */
export const approxTokens=(chars:number)=>Math.ceil(chars/4);
