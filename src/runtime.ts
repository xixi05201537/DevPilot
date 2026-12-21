import {invoke} from '@tauri-apps/api/core'
export type Profile={offline?:boolean;mode:string; env:Record<string,string>;node:string;maven:string;smart:boolean}
export type Policy={metricsPort?:number;alerts?:import('./health').Limits;graceful?:string;grace_ms?:number;health:string;port:number;path:string;debug:number;retries:number;delay:number;notify:boolean}
export type RuntimeProject={root:string;jdk:string;profileConfig?:Profile}
export type RuntimeService={dir:string;policy?:Policy}
export const defaults=():Profile=>({mode:'',env:{local:'',dev:'',test:''},node:'',maven:'',smart:true})
export const policy=(port?:number|null):Policy=>({health:'',port:port||0,path:'/',debug:0,retries:0,delay:5,notify:false})
export function launchService<T extends RuntimeService>(p:RuntimeProject,s:T) {
 const config=p.profileConfig||defaults()
 const env=Object.fromEntries((config.env[config.mode]||'').split(/\r?\n/).filter(x=>x.includes('=')).map(x=>[x.slice(0,x.indexOf('=')).trim(),x.slice(x.indexOf('=')+1)]))
 return {...s,runtime:{...config,...s.policy,profile:config.mode,env}}
}
export const utility=<T=unknown>(op:string,args:Record<string,unknown>={})=>invoke<T>('utility',{op,args})
export type Stats={jdk?:string;processes?:{pid:number;parent:number;name:string;cpu:number;memory:number}[];queued?:boolean;changes?:string[];available_mb?:number;pid:number|null;phase:string;memory:number|null;cpu:number|null;health?:string;detected_port?:number|null;hint?:string;started?:number}
export type BasicService=RuntimeService & {name:string;port:number|null;kind:string;manual?:{mcp:boolean};module:string}
export type BasicProject=RuntimeProject & {name:string;services:BasicService[]}
export function runtimeId(p:BasicProject,s:BasicService){return p.root+'|'+s.dir}
export function matchesText(value:string,query:string,regex:boolean) {
 if(!regex) return value.toLowerCase().includes(query.toLowerCase())
 try{return new RegExp(query,'i').test(value)}catch{return false}
}
