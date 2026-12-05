import React from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import type {Language} from "../../../web/types";

// Agent output is untrusted: keep HTML inert and do not load remote resources.
export function ChatMarkdown({text,language}:{text:string;language:Language}) {
  return <div className="chat-markdown"><Markdown remarkPlugins={[remarkGfm]} skipHtml components={{
    a:({href,children})=><span>{children}{href?` (${href})`:""}</span>,
    img:({alt})=><span>{`[${language==="en"?"Image":"Imagen"}${alt?`: ${alt}`:""}]`}</span>,
  }}>{text}</Markdown></div>;
}
