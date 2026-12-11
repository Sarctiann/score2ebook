// The open session, kept in IndexedDB so the editor page can pick it up after
// the navigation from the start screen. Nothing leaves the browser.
const DB = "s2e";
const STORE = "sessions";
const KEY = "current";

function open() {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DB, 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore(STORE);
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function withStore(mode, work) {
  const db = await open();
  try {
    return await new Promise((resolve, reject) => {
      const transaction = db.transaction(STORE, mode);
      const store = transaction.objectStore(STORE);
      let result;
      const request = work(store);
      if (request) {
        request.onsuccess = () => {
          result = request.result;
        };
        request.onerror = () => reject(request.error);
      }
      transaction.oncomplete = () => resolve(result);
      transaction.onerror = () => reject(transaction.error);
    });
  } finally {
    db.close();
  }
}

export function putSession(value) {
  return withStore("readwrite", (store) => store.put(value, KEY));
}

export function getSession() {
  return withStore("readonly", (store) => store.get(KEY));
}

export function clearSession() {
  return withStore("readwrite", (store) => store.delete(KEY));
}
