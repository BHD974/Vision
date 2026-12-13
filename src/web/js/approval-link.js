// Advisory navigation helpers. Only authenticated Vision endpoints decide or dispatch.
export function requestedApprovalId(search) {
 const value = new URLSearchParams(search).get('approval');
 return value && /^[0-9a-f]{32}$/.test(value) ? value : null;
}
export function displayedProposals(items, requestedId) {
 const ordered = [...items.filter(x=>x.status==='pending'), ...items.filter(x=>x.status!=='pending')];
 if (!requestedId) return {items:ordered.slice(0,100),found:true};
 const selected = ordered.find(x=>x.id===requestedId);
 return {items:selected ? [selected,...ordered.filter(x=>x!==selected).slice(0,99)] : ordered.slice(0,100),found:!!selected};
}
