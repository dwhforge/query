/** Visual authoring of dwhforge-matching's semantic context, not a second plan format.
 * The emitted object goes directly into CompiledPlan.context in the saved Project IR.
 * No LLM or model server is required to edit or execute these rules. */
import type { DatasetMatchingRequest } from "../../lib/bridge";

export type SemanticDimensionForm = {
  id: string; kind: "exact" | "semantic"; policy: "equal" | "left_subset" | "ignore";
  required: boolean; description: string;
  concepts: Array<{id:string;description:string;aliases:string[]}>;
};
export type SemanticContextForm = {
  description: string;
  left: Array<{name:string;description:string}>;
  right: Array<{name:string;description:string}>;
  semantic: {id:string;dimensions:SemanticDimensionForm[];stop_words:string[]};
  bindings: Array<{dimension:string;left:string[];right:string[]}>;
  model_confidence_per_mille: number;
};
export function newSemanticContext(physical:DatasetMatchingRequest["plan"]):SemanticContextForm {
  const comparisons: typeof physical.comparisons = [];
  const uniqueLeft = [...new Set(comparisons.map(x=>x.sourceField))];
  const uniqueRight = [...new Set(comparisons.map(x=>x.targetField))];
  return {
    description:"Match records using the specified business attributes and industry context",
    left:uniqueLeft.map(name=>({name,description:""})),
    right:uniqueRight.map(name=>({name,description:""})),
    semantic:{id:"matching",stop_words:[],dimensions:comparisons.map((c,i)=>({
      id:`attribute_${i+1}`,kind:c.role==="hard_constraint"?"exact":"semantic",
      policy:"equal",required:c.role==="hard_constraint",description:"",concepts:[],
    }))},
    bindings:comparisons.map((c,i)=>({dimension:`attribute_${i+1}`,left:[c.sourceField],right:[c.targetField]})),
    model_confidence_per_mille:700,
  };
}
const field="w-full rounded border border-slate-700 bg-slate-950 px-2 py-1 text-xs";
export function SemanticPlanEditor({value,onChange,leftColumns,rightColumns}:{
  value:SemanticContextForm;onChange:(value:SemanticContextForm)=>void;leftColumns:string[];rightColumns:string[];
}) {
  const change=(patch:Partial<SemanticContextForm>)=>onChange({...value,...patch});
  const updateDimension=(i:number,patch:Partial<SemanticDimensionForm>)=>{
    change({semantic:{...value.semantic,dimensions:value.semantic.dimensions.map((d,j)=>j===i?{...d,...patch}:d)}});
  };
  const updateBinding=(i:number,side:"left"|"right",names:string[])=>{
    // Binding arrays are ordered tuples for exact dimensions. Do not sort the names.
    const bindings=value.bindings.map((b,j)=>j===i?{...b,[side]:names}:b);
    const leftNames=[...new Set(bindings.flatMap(b=>b.left).filter(Boolean))];
    const rightNames=[...new Set(bindings.flatMap(b=>b.right).filter(Boolean))];
    change({bindings,
      left:leftNames.map(name=>value.left.find(f=>f.name===name)??{name,description:""}),
      right:rightNames.map(name=>value.right.find(f=>f.name===name)??{name,description:""})});
  };
  const remove=(i:number)=>{
    const bindings=value.bindings.filter((_,j)=>j!==i);
    const left=new Set(bindings.flatMap(b=>b.left));
    const right=new Set(bindings.flatMap(b=>b.right));
    change({semantic:{...value.semantic,dimensions:value.semantic.dimensions.filter((_,j)=>j!==i)},
      bindings, left:value.left.filter(f=>left.has(f.name)),right:value.right.filter(f=>right.has(f.name))});
  };
  const add=()=>{
    const id=`dimension_${value.semantic.dimensions.length+1}`;
    let unique=id;
    let suffix=2;
    while(value.semantic.dimensions.some(d=>d.id===unique)) unique=`${id}_${suffix++}`;
    const left=value.left[0]?.name??leftColumns[0]??"";
    const right=value.right[0]?.name??rightColumns[0]??"";
    change({semantic:{...value.semantic,dimensions:[...value.semantic.dimensions,
      {id:unique,kind:"semantic",policy:"equal",required:false,description:"",concepts:[]}]},
      bindings:[...value.bindings,{dimension:unique,left:left?[left]:[],right:right?[right]:[]}],
      left:left&&!value.left.some(x=>x.name===left)?[...value.left,{name:left,description:""}]:value.left,
      right:right&&!value.right.some(x=>x.name===right)?[...value.right,{name:right,description:""}]:value.right});
  };
  return <div className="space-y-3 rounded border border-slate-700 p-3" data-testid="semantic-plan-editor">
    <label className="block">Business task and industry context
      <textarea className={field} rows={3} value={value.description} onChange={e=>change({description:e.target.value})}/>
    </label>
    <label className="block">Semantic schema ID<input className={field} value={value.semantic.id}
      onChange={e=>change({semantic:{...value.semantic,id:e.target.value}})}/></label>
    <div className="font-semibold">Semantic dimensions · LEFT ↔ RIGHT</div>
    {value.semantic.dimensions.map((dim,i)=>{
      const binding=value.bindings[i];
      if(!binding)return null;
      return <fieldset key={i} className="rounded border border-slate-700 p-2 space-y-2">
        <div className="grid gap-2 md:grid-cols-3">
          <label>Dimension<input className={field} value={dim.id} onChange={e=>{
            const id=e.target.value;const bindings=value.bindings.map((b,j)=>j===i?{...b,dimension:id}:b);
            onChange({...value,bindings,semantic:{...value.semantic,
              dimensions:value.semantic.dimensions.map((d,j)=>j===i?{...d,id}:d)}});
          }}/></label>
          {(["left","right"] as const).map(side=><label key={side}>{side.toUpperCase()} fields (comma-separated)
            <input className={field} value={binding[side].join(", ")}
              list={`matching-${side}-columns`} onChange={e=>updateBinding(i,side,
                e.target.value.split(",").map(x=>x.trim()).filter(Boolean))} />
            <div className="flex max-h-28 flex-wrap gap-1 overflow-auto">
              {(side==="left"?leftColumns:rightColumns).map(name=><label key={name} className="rounded border border-slate-700 px-1">
                <input type="checkbox" checked={binding[side].includes(name)}
                  onChange={e=>updateBinding(i,side,e.target.checked?[...binding[side],name]:binding[side].filter(x=>x!==name))}/>{name}
              </label>)}
            </div>
            {dim.kind==="exact" && <div className="space-y-1" aria-label={`${side} tuple order`}>
              <span className="text-slate-400">Ordered tuple ({binding[side].length} field(s))</span>
              {binding[side].map((name,index)=><div key={name} className="flex items-center gap-1">
                <span className="min-w-0 flex-1 truncate font-mono">{index+1}. {name}</span>
                <button type="button" className="rounded border border-slate-600 px-2" aria-label={`Move ${side} ${name} up`}
                  disabled={index===0} onClick={()=>{const next=[...binding[side]];[next[index-1],next[index]]=[next[index]!,next[index-1]!];updateBinding(i,side,next);}}>↑</button>
                <button type="button" className="rounded border border-slate-600 px-2" aria-label={`Move ${side} ${name} down`}
                  disabled={index===binding[side].length-1} onClick={()=>{const next=[...binding[side]];[next[index],next[index+1]]=[next[index+1]!,next[index]!];updateBinding(i,side,next);}}>↓</button>
              </div>)}
            </div>}
            <datalist id={`matching-${side}-columns`}>
              {(side==="left"?leftColumns:rightColumns).map(x=><option key={x} value={x}/>)}
            </datalist></label>)}
        </div>
        <div className="grid gap-2 md:grid-cols-3">
          <label>Kind<select className={field} value={dim.kind} onChange={e=>updateDimension(i,{kind:e.target.value as SemanticDimensionForm["kind"],concepts:[]})}>
            <option value="exact">Exact typed value</option><option value="semantic">Semantic concepts</option></select></label>
          <label>Policy<select className={field} value={dim.policy} onChange={e=>updateDimension(i,{policy:e.target.value as SemanticDimensionForm["policy"]})}>
            <option value="equal">Equal</option><option value="left_subset">LEFT subset</option><option value="ignore">Ignore</option></select></label>
          <label className="flex items-center gap-2"><input type="checkbox" checked={dim.required}
            onChange={e=>updateDimension(i,{required:e.target.checked})}/>Required</label>
        </div>
        {dim.kind==="exact" && <p className="text-amber-200">Exact compares ordered typed tuples: LEFT[i] ↔ RIGHT[i]. Both sides must have the same number of fields; NULL or missing parts remain unresolved, never a match.</p>}
        <label className="block">Meaning / extraction instruction<input className={field} value={dim.description}
          onChange={e=>updateDimension(i,{description:e.target.value})}/></label>
        {dim.kind==="semantic" && <div className="space-y-1">
          <div>Known concepts and synonyms (optional)</div>
          {dim.concepts.map((c,j)=><div key={j} className="grid grid-cols-[1fr_2fr_auto] gap-1">
            <input className={field} aria-label={`Concept ${j+1}`} placeholder="Canonical concept" value={c.id}
              onChange={e=>updateDimension(i,{concepts:dim.concepts.map((x,k)=>k===j?{...x,id:e.target.value}:x)})}/>
            <input className={field} aria-label={`Synonyms ${j+1}`} placeholder="Aliases, comma-separated"
              value={c.aliases.join(", ")}
              onChange={e=>updateDimension(i,{concepts:dim.concepts.map((x,k)=>k===j?{...x,aliases:e.target.value.split(",").map(x=>x.trim()).filter(Boolean)}:x)})}/>
            <button type="button" onClick={()=>updateDimension(i,{concepts:dim.concepts.filter((_,k)=>k!==j)})}>×</button>
          </div>)}
          <button type="button" className="rounded border border-slate-600 px-2 py-1" onClick={()=>updateDimension(i,{concepts:[...dim.concepts,{id:"",description:"",aliases:[]}]})}>+ Concept</button>
        </div>}
        <button type="button" className="rounded border border-red-800 px-2 py-1" onClick={()=>remove(i)}>Remove dimension</button>
      </fieldset>;
    })}
    <button type="button" className="rounded border border-slate-600 px-2 py-1" onClick={add}>+ Dimension</button>
    <label className="block">Model confidence threshold (per mille)
      <input type="number" min={0} max={1000} step={10} className={field} value={value.model_confidence_per_mille}
        onChange={e=>change({model_confidence_per_mille:Number(e.target.value)})}/>
    </label>
  </div>;
}
