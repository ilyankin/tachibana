const baseURL = "http://127.0.0.1:4174/tachibana/";

export default {
  webServer: {
    command: "python3 -m http.server 4174 --bind 127.0.0.1 --directory .test-pages",
    url: baseURL,
  },
  use: { baseURL },
};
