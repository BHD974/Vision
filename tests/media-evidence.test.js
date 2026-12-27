const {test}=require('node:test');
const assert=require('node:assert/strict');

test('Media Doctor separates metadata discrepancies from physical integrity',async t=>{
 const {doctorRows}=await import('../src/web/js/media-doctor.js');
 const {activateI18n,createI18n}=await import('../src/web/js/i18n.js');
 t.after(()=>activateI18n(null));
 const technical={width:1280,height:720,profileHeight:2160,videoCodec:'h265',bitDepth:10,bitrate:5000000,
  dynamicRange:'HDR10',audioCodec:'AC3',audioChannels:6,audioLanguages:'French / English',subtitles:'French',path:'private'};
 const finding={kind:'resolution_conflict',mediaId:7,title:'Fixture',severity:'information',technical};
 for(const lang of ['en','fr','it','de','es']){
  activateI18n(createI18n({},lang));
  for(const source of ['radarr','sonarr']){
   const rows=doctorRows({findings:[finding]},source);
   assert.equal(rows.length,1);
   assert.match(rows[0].detail,/1280 × 720/);
   assert.match(rows[0].detail,/2160p/);
   assert.match(rows[0].detail,/HDR10/);
   assert.match(rows[0].detail,/AC3/);
   assert.match(rows[0].detail,/French \/ English/);
   assert.doesNotMatch(rows[0].detail,/private|undefined|null/);
   if(lang==='fr')assert.match(rows[0].detail,/intégrité non vérifiée/);
  }
 }
});
