// Preserve caller options and native fetch response/error semantics.
export function apiFetch(input, options) {
 return fetch(input, options);
}
