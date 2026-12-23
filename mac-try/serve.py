# serve.py PORT LOG: the garden shop in page/, and a file of what the page heard
import http.server, os, sys, urllib.parse
log = open(sys.argv[2], 'w', buffering=1, encoding='utf-8')
class Shop(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *a): super().__init__(*a, directory=os.path.join(os.path.dirname(os.path.abspath(__file__)), 'page'))
    def do_GET(self):
        if self.path.startswith('/log'):
            log.write(urllib.parse.unquote(self.path[5:]) + '\n'); self.send_response(204); self.end_headers(); return
        super().do_GET()
    def log_message(self, *a): pass
http.server.ThreadingHTTPServer(('127.0.0.1', int(sys.argv[1])), Shop).serve_forever()
