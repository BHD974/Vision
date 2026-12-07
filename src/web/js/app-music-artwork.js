import {apiFetch} from '../api.js';
import {createMusicArtworkLoader} from './music-artwork.js';

// A single loader shares request bounds, cache and anonymous diagnostics across views.
export const sharedMusicArtwork=createMusicArtworkLoader(path=>
 apiFetch(path,{cache:'no-store'}).then(response=>{
  if(!response.ok)throw new Error('Artwork HTTP failure');
  return response.json();
 }));
