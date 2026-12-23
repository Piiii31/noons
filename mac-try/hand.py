# hand.py PORT PLAN.json LOG: a stand-in for a model. It does the steps of the plan one after the other, whatever is said.
# A step: ["tool", {args}] ; an argument "control": "=NAME" or "=NAME#2" or "=<role" is looked up in the last answer. A number waits that many seconds. The last step is a text.
import sys, json, re, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
port, plan, log = int(sys.argv[1]), sys.argv[2], sys.argv[3]
def words(c): return c if isinstance(c, str) else ''.join(p.get('text', '') for p in c or [])
def mark(name, text):
    nth = 1
    if '#' in name: name, n = name.rsplit('#', 1); nth = int(n)
    found = [m for m in re.finditer(r'^(.*?)\[([ce]\d+)\]', text, re.M) if (name[0] == '<' and m[1].strip().startswith(name[1:])) or ('"%s"' % name) in m[1]]
    return found[nth - 1][2] if len(found) >= nth else 'c0'
class H(BaseHTTPRequestHandler):
    def log_message(s, *a): pass
    def do_GET(s):
        b = json.dumps({'object': 'list', 'data': [{'id': 'hand', 'object': 'model', 'context_length': 128000, 'supported_parameters': ['tools']}]}).encode()
        s.send_response(200); s.send_header('Content-Type', 'application/json'); s.send_header('Content-Length', str(len(b))); s.end_headers(); s.wfile.write(b)
    def do_POST(s):
        ask = json.loads(s.rfile.read(int(s.headers['Content-Length'])))
        said = ask['messages']; tools = [t['function']['name'] for t in ask.get('tools', [])]
        last = max([i for i, m in enumerate(said) if m['role'] == 'user'] or [0])
        done = [words(m['content']) for m in said[last:] if m['role'] == 'tool']
        steps = json.load(open(plan)); at = 0; n = 0; pause = 0
        with open(log, 'a') as f:
            f.write(json.dumps({'t': time.time(), 'tools': tools, 'said': words(said[last]['content'])[-300:], 'done': len(done), 'last': done[-1] if done else ''}, ensure_ascii=False) + '\n')
        delta = {'content': 'ok'}
        if tools:
            for one in steps:
                if isinstance(one, (int, float)):
                    pause = one if n == len(done) else pause; continue
                if isinstance(one, str): delta = {'content': one}; break
                if n == len(done):
                    args = dict(one[1])
                    for k, v in args.items():
                        if k == 'control' and v.startswith('='): args[k] = mark(v[1:], done[-1] if done else '')
                    delta = {'tool_calls': [{'index': 0, 'id': 'call_%d_%d' % (len(said), n), 'type': 'function', 'function': {'name': one[0], 'arguments': json.dumps(args, ensure_ascii=False)}}]}; break
                n += 1
        time.sleep(pause)
        s.send_response(200); s.send_header('Content-Type', 'text/event-stream'); s.end_headers()
        for piece in ({'choices': [{'index': 0, 'delta': delta}]}, {'choices': [{'index': 0, 'delta': {}, 'finish_reason': 'tool_calls' if 'tool_calls' in delta else 'stop'}], 'usage': {'prompt_tokens': 1000, 'completion_tokens': 20}}):
            s.wfile.write(b'data: ' + json.dumps(piece).encode() + b'\n\n'); s.wfile.flush()
        s.wfile.write(b'data: [DONE]\n\n')
ThreadingHTTPServer(('127.0.0.1', port), H).serve_forever()
