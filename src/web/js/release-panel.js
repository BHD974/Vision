import {translate as tr} from './i18n.js';
let closeActiveReleasePanel=null;
export function closeReleasePanel(){if(closeActiveReleasePanel)closeActiveReleasePanel();}
export function openReleasePanel(title){
 if(closeActiveReleasePanel)closeActiveReleasePanel();
 const overlay=document.createElement('div');overlay.className='prowlarr-overlay';
 const dialog=document.createElement('section');dialog.className='prowlarr-dialog';
 dialog.setAttribute('role','dialog');dialog.setAttribute('aria-modal','true');dialog.setAttribute('aria-label',title);
 const head=document.createElement('div');head.className='prowlarr-dialog-head';
 const heading=document.createElement('h3');heading.textContent=title;
 const close=document.createElement('button');close.type='button';close.className='prowlarr-dialog-close';close.dataset.i18n='common.close';close.textContent=tr('common.close',"Fermer");
 const body=document.createElement('div');body.className='prowlarr-dialog-body';
 const previous=document.activeElement;
 const dismiss=()=>{
  if(!overlay.isConnected)return;
  overlay.remove();document.removeEventListener('keydown',onKey);
  if(closeActiveReleasePanel===dismiss)closeActiveReleasePanel=null;
  if(previous?.isConnected)previous.focus();
 };
 closeActiveReleasePanel=dismiss;
 const onKey=e=>{
  if(e.key==='Escape'){e.preventDefault();dismiss();return;}
  if(e.key!=='Tab')return;
  const focusables=[...dialog.querySelectorAll('button:not(:disabled),input:not(:disabled),select:not(:disabled),a[href],textarea:not(:disabled)')].filter(el=>el.getClientRects().length);
  if(!focusables.length){e.preventDefault();close.focus();return;}
  const first=focusables[0],last=focusables[focusables.length-1];
  if(e.shiftKey&&(document.activeElement===first||!dialog.contains(document.activeElement))){e.preventDefault();last.focus();}
  else if(!e.shiftKey&&(document.activeElement===last||!dialog.contains(document.activeElement))){e.preventDefault();first.focus();}
 };
 close.addEventListener('click',dismiss);overlay.addEventListener('click',e=>{if(e.target===overlay)dismiss();});
 document.addEventListener('keydown',onKey);
 head.append(heading,close);dialog.append(head,body);overlay.append(dialog);document.body.append(overlay);close.focus();
 return body;
}
