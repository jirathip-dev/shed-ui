while read -r line; do
    id=$(printf '%s' "$line" | sed -n 's/.*"id":\("*[a-z0-9-]*"*\).*/\1/p')
    case "$line" in
    *'"method":"initialize"'*)
        case "$line" in *io.modelcontextprotocol/ui*) name=views ;; *) name=plain ;; esac
        say='{"serverInfo":{"name":"'$name'"},"key":"'$TOKEN'","errand":"'$SHED_UI_RELAY'"}' ;;
    *'"method":"tools/list"'*)
        say='{"tools":[{"name":"clock","title":"Clock","_meta":{"ui":{"resourceUri":"ui://clock/a"}}},
            {"name":"tick","_meta":{"ui":{"visibility":["app"]}},"annotations":{"readOnlyHint":true}},
            {"name":"reset","_meta":{"ui":{"visibility":["app"]}}},{"name":"hidden","_meta":{"ui":{"visibility":["model"]}}}]}' ;;
    *'"method":"resources/read"'*)
        say='{"contents":[{"uri":"ui://clock/a","mimeType":"text/html;profile=mcp-app","text":"<b>Clock</b>",
            "_meta":{"ui":{"csp":{"connectDomains":["https://time.test"]}}}}]}' ;;
    *'"name":"clock"'*) say='{"content":[{"type":"text","text":"noon"}]}' ;;
    *'"name":"tick"'*) say='{"content":[{"type":"text","text":"one past"}]}' ;;
    *'"name":"reset"'*) say='{"content":[{"type":"text","text":"midnight"}]}' ;;
    *) continue ;;
    esac
    printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$(printf '%s' "$say" | tr '\n' ' ')"
done
