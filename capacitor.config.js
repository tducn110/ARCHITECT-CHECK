// Movies là web server-rendered (Express + EJS), không build static được.
// App Android là vỏ WebView trỏ về server web qua server.url.
// Đổi CAPACITOR_SERVER_URL khi deploy domain thật (HTTPS thì bỏ cleartext).
module.exports = {
  appId: 'com.example.cineverse',
  appName: 'CineVerse',
  webDir: 'mobile-www',
  server: {
    url: process.env.CAPACITOR_SERVER_URL || 'http://192.168.1.20:5000',
    cleartext: true
  }
};
