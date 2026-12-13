//! 离线查询包单文件 HTML 模板（技术文档 §4.6.1）。
//! 内联 CSS + 原生 JS（Web Crypto，不引入任何加密库 / 网络请求）。

use sha2::Digest;
use tera::{Context, Tera};

use super::crypto::PackageSeal;

/// 模板变量：考试名、盐、密文记录、完整性摘要、迭代次数
pub fn render(exam_name: &str, seal: &PackageSeal, iterations: u32) -> Result<String, String> {
    let records_json = serde_json::to_string(&seal.records).map_err(|e| e.to_string())?;
    // 完整性摘要必须针对「内联到 HTML 的同一串字节」计算，浏览器才能逐字节校验
    let digest = hex::encode(sha2::Sha256::digest(records_json.as_bytes()));

    let mut tera = Tera::default();
    tera.add_raw_template("score_query", HTML).map_err(|e| e.to_string())?;
    let mut ctx = Context::new();
    ctx.insert("exam_name", exam_name);
    ctx.insert("salt_b64", &seal.salt_b64);
    ctx.insert("records_json", &records_json);
    ctx.insert("integrity", &digest);
    ctx.insert("iterations", &iterations);
    tera.render("score_query", &ctx).map_err(|e| e.to_string())
}

const HTML: &str = r##"<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{{ exam_name }} · 成绩查询</title>
<style>
:root{color-scheme:dark;--bg:#0d1117;--card:#161b22;--line:#30363d;--fg:#e6edf3;--muted:#8b949e;--blue:#58a6ff;--red:#f85149;--green:#3fb950}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:15px/1.6 -apple-system,"Segoe UI","Microsoft YaHei",sans-serif}
main{max-width:720px;margin:0 auto;padding:32px 20px}
h1{font-size:22px;margin:0 0 4px}h2{font-size:16px;margin:24px 0 10px}
.muted{color:var(--muted);font-size:13px}.card{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:20px;margin:16px 0}
label{display:block;font-size:13px;color:var(--muted);margin-bottom:4px}
input{width:100%;background:#0d1117;color:var(--fg);border:1px solid var(--line);border-radius:6px;padding:10px 12px;font-size:16px;margin-bottom:12px}
button{background:var(--blue);color:#06121f;border:0;border-radius:6px;padding:10px 20px;font-size:15px;font-weight:600;cursor:pointer;width:100%}
button:disabled{opacity:.5;cursor:wait}
.err{color:var(--red);font-size:14px}.hide{display:none}
.score{font-size:48px;font-weight:700;color:var(--blue)}.rank{font-size:20px;color:var(--green)}
table{width:100%;border-collapse:collapse;font-size:14px}th,td{text-align:left;padding:8px 6px;border-bottom:1px solid var(--line)}
th{color:var(--muted);font-weight:500}.wrong{color:var(--red)}.ok{color:var(--green)}
.note{color:var(--muted);font-size:12px;border-top:1px solid var(--line);padding-top:12px;margin-top:20px}
</style>
</head>
<body>
<main>
  <h1>{{ exam_name }}</h1>
  <p class="muted">离线成绩查询 · 无需联网 · 请输入学号与查询码</p>

  <div id="login" class="card">
    <label for="no">学号</label>
    <input id="no" autocomplete="off" placeholder="学号">
    <label for="code">查询码</label>
    <input id="code" type="password" autocomplete="off" placeholder="老师告知的查询码">
    <button id="btn" onclick="unlock()">查询成绩</button>
    <p id="err" class="err hide"></p>
  </div>

  <div id="result" class="hide">
    <div class="card">
      <p class="muted" id="who"></p>
      <div class="score" id="total"></div>
      <div class="rank" id="rankline"></div>
      <p class="muted" id="classline"></p>
    </div>
    <h2>逐题明细</h2>
    <div class="card"><table id="detail"><thead><tr><th>题号</th><th>题型</th><th>得分</th><th>说明</th></tr></thead><tbody></tbody></table></div>
    <p class="note">本查询包为单文件、内含全班加密数据，仅用于防随手翻看，不代表抗专业破解。请勿外传；查询码与文件分开保存。</p>
  </div>
</main>
<script>
const SALT_B64="{{ salt_b64 }}";
const RECORDS={{ records_json|safe }};
const INTEGRITY="{{ integrity }}";
const ITERATIONS={{ iterations }};
const enc=new TextEncoder(), dec=new TextDecoder();
function b64(s){const bin=atob(s);const a=new Uint8Array(bin.length);for(let i=0;i<bin.length;i++)a[i]=bin.charCodeAt(i);return a;}
function hex(buf){return Array.from(new Uint8Array(buf)).map(b=>b.toString(16).padStart(2,'0')).join('');}
function showErr(m){const e=document.getElementById('err');e.textContent=m;e.classList.remove('hide');}
async function keyId(no){const d=await crypto.subtle.digest('SHA-256',enc.encode(no));return hex(d).slice(0,32);}
async function checkIntegrity(){const h=hex(await crypto.subtle.digest('SHA-256',enc.encode(JSON.stringify(RECORDS))));return h===INTEGRITY;}
async function unlock(){
  document.getElementById('btn').disabled=true;
  document.getElementById('err').classList.add('hide');
  try{
    if(!(await checkIntegrity())){showErr('文件已损坏或校验失败，请向老师重新获取查询包。');return;}
    const no=document.getElementById('no').value.trim();
    const code=document.getElementById('code').value.trim();
    if(!no||!code){showErr('请填写学号和查询码。');return;}
    const kid=await keyId(no);
    const rec=RECORDS.find(r=>r.key_id===kid);
    if(!rec){showErr('学号不存在于本查询包，请核对学号。');return;}
    const baseKey=await crypto.subtle.importKey('raw',enc.encode(no+code),'PBKDF2',false,['deriveKey']);
    const key=await crypto.subtle.deriveKey({name:'PBKDF2',salt:b64(SALT_B64),iterations:ITERATIONS,hash:'SHA-256'},baseKey,{name:'AES-GCM',length:256},false,['decrypt']);
    let plain;
    try{plain=await crypto.subtle.decrypt({name:'AES-GCM',iv:b64(rec.nonce)},key,b64(rec.ciphertext));}
    catch(e){showErr('学号或查询码不正确。');return;}
    const data=JSON.parse(dec.decode(plain));
    render(data);
  }catch(e){showErr('查询失败：'+e.message);}
  finally{document.getElementById('btn').disabled=false;}
}
function render(d){
  document.getElementById('login').classList.add('hide');
  document.getElementById('result').classList.remove('hide');
  document.getElementById('who').textContent=d.name+' · 学号 '+d.student_no;
  document.getElementById('total').textContent=d.total.toFixed(1)+' 分';
  document.getElementById('rankline').textContent='班级排名 '+d.class_rank+' / '+d.student_count;
  document.getElementById('classline').textContent='超过 '+(d.percentile*100).toFixed(0)+'% 的同学 · 班级平均 '+d.class_avg.toFixed(1)+' 分';
  const tb=document.querySelector('#detail tbody');tb.innerHTML='';
  for(const q of d.questions){
    const tr=document.createElement('tr');
    tr.innerHTML='<td>'+q.question_no+'</td><td>'+(q.type==='objective'?'选择题':'主观题')+'</td><td class="'+(q.score>=q.full_score?'ok':'wrong')+'">'+q.score+' / '+q.full_score+'</td><td>'+(q.comment||'')+'</td>';
    tb.appendChild(tr);
  }
}
</script>
</body>
</html>"##;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::crypto::{encrypt_record, random_salt, seal_records};

    #[test]
    fn renders_self_contained_html() {
        let salt = random_salt();
        let mut recs = vec![encrypt_record("S10001code", &salt, br#"{"total":90}"#).unwrap()];
        let seal = seal_records(&salt, &mut recs, &["S10001".to_string()]).unwrap();
        let html = render("期中数学", &seal, 120_000).unwrap();
        assert!(html.contains("期中数学"));
        assert!(html.contains("crypto.subtle"));
        assert!(html.contains("PBKDF2"));
        assert!(html.contains("SHA-256"));
        assert!(html.contains(&seal.integrity_sha256[..8]) || html.contains("integrity"));
        assert!(!html.contains("<script src=")); // 无外部脚本
        assert!(!html.contains("http://") && !html.contains("https://")); // 零网络请求
    }
}
