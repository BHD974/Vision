// Preserve caller options and native fetch response/error semantics.
export function apiFetch(input, options) {
 return fetch(input, options);
}

// Shared JSON contract for integration modules; preserve native fetch for other callers.
export async function readApiJson(path, options, fallback) {
 const response = await apiFetch(path, {credentials:'same-origin',cache:'no-store',...options});
 const data = await response.json().catch(() => ({}));
 if (!response.ok) throw Error(data.error || fallback());
 return data;
}
