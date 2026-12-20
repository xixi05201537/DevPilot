import {computed,ref} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {listen} from '@tauri-apps/api/event'
import {getVersion} from '@tauri-apps/api/app'
import {studio,stored} from './studio'

type Release={version:string;newer:boolean;size:number|null;digest:string|null;notes:string;assets:{name:string;digest?:string;browser_download_url:string}[]}
export const current=ref(''),versions=ref<Release[]>([]),latest=computed(()=>versions.value[0])
export const automatic=stored('automaticUpdates',true),checking=ref(false),updating=ref(false),percent=ref(0),notice=ref('')
export function monitorUpdates(){
 getVersion().then(v=>current.value=v).catch(()=>{})
 const check=()=>{if(automatic.value)checkUpdates()}
 check()
 window.setInterval(check,6*3600*1000)
}
export async function checkUpdates(){
 if(checking.value||updating.value)return
 checking.value=true;notice.value=''
 try{
  versions.value=await studio<Release[]>('versions')
  notice.value=!latest.value?'暂无公开稳定版':latest.value.newer?'发现新版本 '+latest.value.version:'当前版本已是最新'
 }catch(e){notice.value=String(e)}finally{checking.value=false}
}
export async function installUpdate(){
 const release=latest.value
 if(checking.value||updating.value||!release?.newer||!release.digest||!release.size)return
 updating.value=true;percent.value=0;notice.value='正在确认版本和校验信息…'
 let stop:(()=>void)|undefined
 try{
  stop=await listen<number>('update-progress',e=>{percent.value=e.payload;notice.value=percent.value===100?'正在校验安装包…':'正在下载更新…'})
  await invoke('install_update',{tag:release.version,digest:release.digest})
  notice.value='更新已就绪，正在重启…'
 }catch(e){notice.value=String(e);updating.value=false}finally{stop?.()}
}
