/* global db */
// CineVerse v2 - Multi-database initialization for microservices
const adminDb = db.getSiblingDB('admin');
adminDb.auth('admin', 'cineverse_dev_password');

// 1. Identity Service Database
const identityDb = db.getSiblingDB('cineverse_identity');
identityDb.createUser({
  user: 'identity_user',
  pwd: 'identity_secure_password',
  roles: [{ role: 'readWrite', db: 'cineverse_identity' }]
});

// 2. Catalog Service Database
const catalogDb = db.getSiblingDB('cineverse_catalog');
catalogDb.createUser({
  user: 'catalog_user',
  pwd: 'catalog_secure_password',
  roles: [{ role: 'readWrite', db: 'cineverse_catalog' }]
});

// 3. User Activity Service Database (Watch History, Favorites)
const activityDb = db.getSiblingDB('cineverse_activity');
activityDb.createUser({
  user: 'activity_user',
  pwd: 'activity_secure_password',
  roles: [{ role: 'readWrite', db: 'cineverse_activity' }]
});

// 4. Playback Service Database (Entitlements, Playback Tokens)
const playbackDb = db.getSiblingDB('cineverse_playback');
playbackDb.createUser({
  user: 'playback_user',
  pwd: 'playback_secure_password',
  roles: [{ role: 'readWrite', db: 'cineverse_playback' }]
});

// 5. Default database for legacy compatibility during migration tests
const legacyDb = db.getSiblingDB('cineverse');
legacyDb.createUser({
  user: 'cineverse_user',
  pwd: 'cineverse_dev_password',
  roles: [{ role: 'readWrite', db: 'cineverse' }]
});
