const {test}=require('node:test');
const assert=require('node:assert/strict');
const {safePoster,shouldLoadPoster,notePosterFailure}=require('../src/web/js/dom.js');
test('only numeric local Plex poster paths are allowed',()=>{
 assert.equal(safePoster('/api/plex/poster/123'),'/api/plex/poster/123');
 for(const path of ['/api/plex/poster/0','/api/plex/poster/1?token=x','/api/plex/poster/../settings','//evil.test/api/plex/poster/1'])assert.equal(safePoster(path),null);
});

test('a failing Plex poster is not requested repeatedly within the page session',()=>{
 const url='/api/plex/poster/999999';
 assert.equal(shouldLoadPoster(url),true);
 notePosterFailure(url);
 assert.equal(shouldLoadPoster(url),false);
 assert.equal(shouldLoadPoster('/api/plex/poster/123'),true);
 notePosterFailure('https://image.tmdb.org/t/p/w185/demo.jpg');
 assert.equal(shouldLoadPoster('https://image.tmdb.org/t/p/w185/demo.jpg'),true);
});
