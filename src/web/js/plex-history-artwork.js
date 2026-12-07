import {musicArtworkIdentity} from './music-artwork.js';

/** Provides an exact album fallback only when Plex supplies artist and album metadata. */
export function plexHistoryFallback(item,loadArtwork){
 return musicArtworkIdentity(item)?()=>loadArtwork(item):null;
}
