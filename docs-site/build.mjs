import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
const root=path.dirname(fileURLToPath(import.meta.url)),out=path.join(root,'dist');
import {sourceCatalog} from './source-catalog.mjs';
import {landing} from './landing.mjs';
import {ghost,mark} from './ghost.mjs';
const catalog=sourceCatalog();
const version=catalog.version,base='https://ghostanswer.vercel.app',repo='https://github.com/MN-company/ghostanswer';
const nav=[['quickstart','Install','Start here'],['quickstart-it','Installare','In italiano'],['how-it-works','How it works','Start here'],['connections','Connections','Use it'],['mcp','ChatGPT, Claude and MCP','Use it'],['tools','Tool explorer','Use it'],['api','API for other programs','Use it'],['plugins','Write a plugin','Use it'],['operations','Keep it running','Look after it'],['security','Security and limits','Look after it'],['how-it-works-it','Come funziona','In italiano'],['connections-it','Collegamenti','In italiano'],['mcp-it','ChatGPT, Claude e MCP','In italiano'],['api-it','API per altri programmi','In italiano'],['plugins-it','Scrivere un plugin','In italiano'],['operations-it','Tenerlo in funzione','In italiano'],['security-it','Sicurezza e limiti','In italiano']];
const groups=['Start here','Use it','Look after it','In italiano'];
const docs=Object.fromEntries(nav.filter(([s])=>s!=='tools').map(([s])=>[s,fs.readFileSync(path.join(root,'content',s+'.md'),'utf8')]));
if(catalog.version!==version||catalog.tools.length!==95||catalog.compact_names.length!==23||new Set(catalog.tools.map(t=>t.name)).size!==95)throw Error('Invalid reference catalog');
const compact=new Set(catalog.compact_names),tools=new Map(catalog.tools.map(t=>[t.name,t]));
const esc=s=>String(s).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;').replaceAll("'","&#39;");
const href=s=>'/docs/'+s+'/';
const slugify=s=>s.toLowerCase().replace(/[^a-z0-9]+/g,'-').replace(/^-|-$/g,'')||'section';
function inline(s){
  const pieces=[];const token=v=>{pieces.push(v);return '\u0001'+(pieces.length-1)+'\u0002';};
  s=s.replace(/\x60([^\x60]+)\x60/g,(_,v)=>token('<code>'+esc(v)+'</code>'));
  s=s.replace(/\[([^\]]+)\]\((\/[^)\s]*|https:\/\/[^)\s]*)\)/g,(_,label,url)=>token('<a href="'+esc(url)+'">'+esc(label)+'</a>'));
  return esc(s).replace(/\*\*([^*]+)\*\*/g,'<strong>$1</strong>').replace(/\u0001(\d+)\u0002/g,(_,i)=>pieces[Number(i)]);
}
function markdown(s){
  let html='',code=false,list='',paragraph=[],headings=[],ids=new Map();
  const flush=()=>{if(paragraph.length){html+='<p>'+inline(paragraph.join(' '))+'</p>';paragraph=[];}};
  const close=()=>{if(list){html+='</'+list+'>';list='';}};
  for(const line of s.split('\n')){
    if(line.startsWith('~~~')){flush();close();html+=code?'</code></pre>':'<pre><code>';code=!code;continue;}
    if(code){html+=esc(line)+'\n';continue;}
    const h=line.match(/^(#{1,4}) (.+)$/);
    if(h){flush();close();const n=h[1].length,key=slugify(h[2]),count=ids.get(key)||0,id=key+(count?'-'+(count+1):'');ids.set(key,count+1);if(n===2)headings.push([id,h[2]]);html+='<h'+n+' id="'+id+'">'+inline(h[2])+'</h'+n+'>';continue;}
    const item=line.match(/^(-|\d+\.) (.*)$/);
    if(item){flush();const tag=item[1]==='-'?'ul':'ol';if(tag!==list){close();list=tag;html+='<'+tag+'>';}html+='<li>'+inline(item[2])+'</li>';continue;}
    if(!line.trim()){flush();close();continue;}close();paragraph.push(line);
  }
  flush();close();if(code)throw Error('Unclosed code block');return {html,headings};
}
function write(file,content){const p=path.join(out,file);fs.mkdirSync(path.dirname(p),{recursive:true});fs.writeFileSync(p,content);}
const words={
  en:{toc:'On this page',skip:'Skip to content',guide:'Guide',lang:'it',language:'Italiano',browse:'Browse the guide',all:'Everything as text',machines:'This page for machines',independent:'Independent project, not affiliated with WhatsApp or Meta.',security:'Security',operations:'Operations'},
  it:{toc:'In questa pagina',skip:'Vai al contenuto',guide:'Guida',lang:'en',language:'English',browse:'Sfoglia la guida',all:'Tutto come testo',machines:'Questa pagina per le macchine',independent:'Progetto indipendente, non affiliato a WhatsApp o a Meta.',security:'Sicurezza',operations:'Manutenzione'},
};
function page(title,body,slug,headings=[]){
  const italian=slug.endsWith('-it'),home=italian?'/':'/en/',t=words[italian?'it':'en'];
  // The same page in the other language; the generated pages exist only in English.
  const twin=italian?slug.slice(0,-3):slug+'-it',other=href(docs[twin]?twin:'quickstart-it'),security=href(italian?'security-it':'security'),operations=href(italian?'operations-it':'operations');
  const sidebar=groups.filter(g=>(g==='In italiano')===italian).map(group=>'<div class="nav-group"><p>'+group+'</p>'+nav.filter(x=>x[2]===group).map(([id,label])=>'<a '+(slug===id?'aria-current="page" ':'')+'href="'+href(id)+'">'+esc(label)+'</a>').join('')+'</div>').join('');
  const toc=headings.length?'<nav class="toc" aria-label="'+t.toc+'"><p>'+t.toc+'</p>'+headings.map(([id,label])=>'<a href="#'+id+'">'+esc(label)+'</a>').join('')+'</nav>':'';
  const canonical=base+(slug==='index'?'/docs/':href(slug));
  const source=slug==='tools'?'/tools.json':slug==='index'?'/llms.txt':'/docs/'+slug+'.md';
  const markdownFile=slug==='index'?'/docs/quickstart.md':'/docs/'+slug+'.md';
  const brand='<a class="brand" href="'+home+'" aria-label="GhostAnswer home">'+ghost()+'<span>GhostAnswer</span></a>';
  return `<!doctype html>
<html lang="${italian?'it':'en'}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="theme-color" content="#2F4BFF">
<title>${esc(title)} | GhostAnswer</title><meta name="description" content="GhostAnswer is a self-hosted personal assistant for WhatsApp. Replies in your style, memory, reminders, calls and MCP.">
<link rel="canonical" href="${canonical}"><link rel="icon" href="/mark.svg" type="image/svg+xml"><link rel="stylesheet" href="/styles.css"><link rel="describedby" href="/llms.txt" type="text/plain"><link rel="alternate" type="text/markdown" href="${markdownFile}"></head>
<body class="reading"><a class="skip" href="#main">${t.skip}</a>
<header class="site-head"><nav class="shell" aria-label="Main">${brand}<div class="site-links"><a href="${italian?href('quickstart-it'):'/docs/'}">${t.guide}</a><a class="wide-only" href="${repo}">GitHub</a><a href="${other}" lang="${t.lang}" hreflang="${t.lang}">${t.language}</a></div></nav></header>
<main id="main"><div class="docs-layout shell">
<aside class="docs-nav" aria-label="${t.guide}"><details class="docs-disclosure" open><summary>${t.browse}</summary><nav aria-label="Sections">${sidebar}</nav><a class="all-text" href="/llms-full.txt">${t.all}</a></details></aside>
<article>${body}<p class="doc-foot"><a href="${source}">${t.machines}</a></p></article>${toc}
</div></main>
<footer class="site-foot"><div class="shell"><div>${brand}<p>${t.independent}</p></div><nav aria-label="Footer"><a href="${security}">${t.security}</a><a href="${operations}">${t.operations}</a><a href="${repo}">GitHub</a><a href="/llms.txt">llms.txt</a></nav><p>v${version}</p></div></footer>
<script src="/site.js" defer></script></body></html>
`;
}
fs.rmSync(out,{recursive:true,force:true});fs.mkdirSync(out,{recursive:true});
for(const f of ['styles.css','site.js','geist.woff2','geist-OFL.txt'])write(f,fs.readFileSync(path.join(root,'assets',f)));
write('mark.svg',mark);
// The demo video is optional: the page shows it only when the file is there.
const asset=f=>fs.existsSync(path.join(root,'assets',f)),hasVideo=asset('demo.mp4'),hasPoster=asset('demo-poster.jpg');
if(hasVideo)for(const f of ['demo.mp4','demo-poster.jpg'].filter(asset))write(f,fs.readFileSync(path.join(root,'assets',f)));
const site={base,repo,version,hasVideo,hasPoster};
write('index.html',landing('it',site));write('en/index.html',landing('en',site));
for(const [s,label] of nav){if(s==='tools')continue;const m=markdown(docs[s]);write('docs/'+s+'.md',docs[s]);write('docs/'+s+'/index.html',page(label,m.html,s,m.headings));}
const toolsText='# MCP tool reference — '+version+'\n\nGenerated from the native source catalog. 95 native contracts; 23 native adaptive-core tools, plus the call_tool dispatcher. Live authenticated tools/list is authoritative.\n\n'+catalog.tools.map(t=>'## '+t.name+'\n\n'+t.description+'\n\n~~~json\n'+JSON.stringify(t.inputSchema,null,2)+'\n~~~\n').join('\n');
write('docs/tools.md',toolsText);write('tools.json',JSON.stringify(catalog,null,2)+'\n');
const rows=catalog.tools.map(t=>'<details class="tool-row" id="tool-'+esc(t.name)+'" data-tool="'+esc((t.name+' '+t.description).toLowerCase())+'" data-compact="'+compact.has(t.name)+'" data-readonly="'+(t.annotations?.readOnlyHint===true)+'"><summary><code>'+esc(t.name)+'</code><span>'+(t.annotations?.readOnlyHint?'Read only':'Review authority')+'</span></summary><p>'+esc(t.description)+'</p><pre><code>'+esc(JSON.stringify(t.inputSchema,null,2))+'</code></pre></details>').join('');
write('docs/tools/index.html',page('Tool explorer','<h1>MCP tool explorer</h1><p>95 reference tools. 23 native tools in the adaptive core, plus the call_tool dispatcher. The live authenticated tools/list is authoritative.</p><p class="link-row"><a href="/tools.json">JSON contracts</a> <a href="/docs/tools.md">Markdown reference</a></p><div class="tool-controls"><div><label for="tool-filter">Find a tool</label><input id="tool-filter" type="search" placeholder="Search name or purpose"></div><div><label for="tool-mode">Catalog</label><select id="tool-mode"><option value="all">All tools</option><option value="compact">Adaptive core</option><option value="readonly">Annotated read-only</option></select></div></div><p id="tool-count" role="status">95 tools</p><div id="tool-empty" hidden><p>No matching tools. Change your search or catalog.</p><button id="tool-clear" type="button" class="copy">Clear filters</button></div>'+rows,'tools'));
write('docs/index.html',page('Documentation','<h1>Documentation</h1><p>Install GhostAnswer, decide what it can do, and keep it running.</p>'+groups.map(group=>'<section class="doc-index"><h2>'+group+'</h2>'+nav.filter(x=>x[2]===group).map(([s,l])=>'<a href="'+href(s)+'">'+esc(l)+'</a>').join('')+'</section>').join(''),'index'));
write('llms.txt','# GhostAnswer '+version+'\n\n> Self-hosted personal assistant for WhatsApp, with an MCP server.\n\n'+nav.map(([s,l])=>'- ['+l+']('+base+'/docs/'+s+'.md)').join('\n')+'\n- [Complete text]('+base+'/llms-full.txt)\n- [Tool schemas]('+base+'/tools.json)\n');
write('llms-full.txt',nav.filter(([s])=>s!=='tools').map(([s])=>docs[s]).join('\n\n---\n\n')+'\n\n'+toolsText);
write('robots.txt','User-agent: *\nAllow: /\nSitemap: '+base+'/sitemap.xml\n');
write('sitemap.xml','<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">'+['/','/en/','/docs/',...nav.map(([s])=>href(s))].map(u=>'<url><loc>'+base+u+'</loc></url>').join('')+'</urlset>');
console.log('Built documentation: '+nav.length+' sections, '+catalog.tools.length+' reference tool schemas');
