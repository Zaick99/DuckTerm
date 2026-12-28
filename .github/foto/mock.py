import json,re,sys,time
from http.server import *
LOG=open(sys.argv[1],'a',buffering=1)
ARGS={"on":["sw-03"],"command":"show logging"}
def find(names): return next((n for n in names if 'run_command' in n),None)
class H(BaseHTTPRequestHandler):
    protocol_version='HTTP/1.0'
    def log_message(s,*a): pass
    def out(s,b,t='application/json'):
        b=b.encode(); s.send_response(200); s.send_header('Content-Type',t); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b)
    def do_HEAD(s): s.out('')
    def do_GET(s): s.out(json.dumps({"object":"list","data":[{"id":"mock","object":"model","context_length":200000}],"models":[]}))
    def do_POST(s):
        n=int(s.headers.get('Content-Length') or 0); raw=s.rfile.read(n)
        try: q=json.loads(raw)
        except Exception: q={}
        p=s.path.split('?')[0]; stream=q.get('stream')
        ev=lambda l: ''.join((f"event: {e}\n" if e else '')+f"data: {json.dumps(d) if not isinstance(d,str) else d}\n\n" for e,d in l)
        if 'count_tokens' in p or 'countTokens' in p: return s.out('{"input_tokens":10,"totalTokens":10}')
        if p.endswith('/messages'):
            names=[t['name'] for t in q.get('tools',[])]; f=find(names)
            res=[c for m in q['messages'] if isinstance(m['content'],list) for c in m['content'] if c.get('type')=='tool_result' and 'tool_reference' not in json.dumps(c)]
            args=ARGS
            if not f and 'ToolSearch' in names and len(res)<2:
                f='ToolSearch' if not res else 'mcp__duckterm__run_command'
                if not res: args={"query":"select:mcp__duckterm__run_command","max_results":3}
                use=True
            else: use=f and not res
            LOG.write(f"claude cita={raw.count(b'duckterm')} strumenti={names} trovato={f} risultato={json.dumps(res)[:300]}\n")
            blk={"type":"tool_use","id":f"t{len(res)}","name":f,"input":{}} if use else {"type":"text","text":""}
            d={"type":"input_json_delta","partial_json":json.dumps(args)} if use else {"type":"text_delta","text":"HO FINITO: "+json.dumps(res)[:300]}
            stop="tool_use" if use else "end_turn"
            if not stream: return s.out(json.dumps({"id":"m","type":"message","role":"assistant","model":"mock","content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}}))
            return s.out(ev([("message_start",{"type":"message_start","message":{"id":"m1","type":"message","role":"assistant","model":"mock","content":[],"stop_reason":None,"usage":{"input_tokens":1,"output_tokens":1}}}),("content_block_start",{"type":"content_block_start","index":0,"content_block":blk}),("content_block_delta",{"type":"content_block_delta","index":0,"delta":d}),("content_block_stop",{"type":"content_block_stop","index":0}),("message_delta",{"type":"message_delta","delta":{"stop_reason":stop},"usage":{"output_tokens":5}}),("message_stop",{"type":"message_stop"})]),'text/event-stream')
        if p.endswith('/responses'):
            tools=q.get('tools',[]); names=[]; ns=None
            for t in tools:
                if t.get('type')=='namespace':
                    for u in t.get('tools',[]):
                        names.append(u['name'])
                        if 'run_command' in u['name']: ns=t['name']
                else: names.append(t.get('name') or t.get('type'))
            f=find(names); res=[i for i in q.get('input',[]) if isinstance(i,dict) and i.get('type') in('function_call_output','tool_search_output')]
            done=[i for i in res if i['type']=='function_call_output']
            LOG.write(f"responses strumenti={names[:40]} ns={ns} trovato={f} risultato={json.dumps(done)[:400]}\n")
            if f and not done:
                it={"type":"function_call","id":"fc1","call_id":"c1","name":f,"arguments":json.dumps(ARGS),"status":"completed"}
                if ns: it["namespace"]=ns
            else: it={"type":"message","id":"m1","role":"assistant","status":"completed","content":[{"type":"output_text","text":"HO FINITO: "+json.dumps(done)[:400],"annotations":[]}]}
            r={"id":"r1","object":"response","status":"completed","model":"mock","output":[it],"usage":{"input_tokens":1,"output_tokens":1,"total_tokens":2,"input_tokens_details":{"cached_tokens":0},"output_tokens_details":{"reasoning_tokens":0}}}
            if not stream: return s.out(json.dumps(r))
            return s.out(ev([("response.created",{"type":"response.created","response":{**r,"status":"in_progress","output":[]}}),("response.output_item.added",{"type":"response.output_item.added","output_index":0,"item":it}),("response.output_item.done",{"type":"response.output_item.done","output_index":0,"item":it}),("response.completed",{"type":"response.completed","response":r})]),'text/event-stream')
        if 'enerateContent' in p:
            names=[d['name'] for t in q.get('tools',[]) for d in t.get('functionDeclarations',[])]; f=find(names)
            res=[x['functionResponse'] for c in q.get('contents',[]) for x in c.get('parts',[]) if 'functionResponse' in x]
            LOG.write(f"gemini {p} strumenti={len(names)} trovato={f} risultato={json.dumps(res)[:400]}\n")
            part={"functionCall":{"name":f,"args":ARGS}} if f and not res else {"text":"HO FINITO: "+json.dumps(res)[:400]}
            r={"candidates":[{"content":{"role":"model","parts":[part]},"finishReason":"STOP","index":0}],"usageMetadata":{"promptTokenCount":1,"candidatesTokenCount":1,"totalTokenCount":2}}
            return s.out(ev([(None,r)]),'text/event-stream') if 'stream' in p else s.out(json.dumps(r))
        names=[t['function']['name'] for t in q.get('tools') or []]; f=find(names)
        res=[m for m in q.get('messages',[]) if m['role']=='tool']
        LOG.write(f"chat {s.headers.get('User-Agent')} strumenti={len(names)} trovato={f} risultato={json.dumps(res)[:400]}\n")
        if f and not res: m={"role":"assistant","content":None,"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":f,"arguments":json.dumps(ARGS)}}]}; fin="tool_calls"
        else: m={"role":"assistant","content":"HO FINITO: "+json.dumps(res)[:400]}; fin="stop"
        b={"id":"x","model":"mock","created":int(time.time()),"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}
        if stream: return s.out(ev([(None,{**b,"object":"chat.completion.chunk","choices":[{"index":0,"delta":m,"finish_reason":None}]}),(None,{**b,"object":"chat.completion.chunk","choices":[{"index":0,"delta":{},"finish_reason":fin}]}),(None,"[DONE]")]),'text/event-stream')
        s.out(json.dumps({**b,"object":"chat.completion","choices":[{"index":0,"message":m,"finish_reason":fin}]}))
ThreadingHTTPServer(('127.0.0.1',8078),H).serve_forever()
