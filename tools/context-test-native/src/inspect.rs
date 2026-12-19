//! Read-only queries over registered kernel resources. No Reflect writes.
use super::{
    error,
    BrpResult,
    Session,
};
use bevy::prelude::*;
use kernel_input::{
    PointerCaptureState,
    UiInputGate,
};
use kernel_introspect::{
    FrameMetrics,
    InspectableRegistry,
    InspectorValue,
    LogRingBuffer,
    SelectedEntities,
};
use serde_json::{
    json,
    Value,
};

pub const QUERIES: &[&str] = &[
    "entities",
    "entity",
    "resources",
    "inspector",
    "input",
    "camera",
    "project",
    "ray",
    "metrics",
    "logs",
];
fn handle(
    w: &World,
    id: Entity,
) -> String {
    let s = w.resource::<Session>();
    format!("{}:{}:{}", s.scope, s.epoch, id.to_bits())
}
fn ids(w: &World) -> impl Iterator<Item = Entity> + '_ {
    w.archetypes()
        .iter()
        .flat_map(|a| a.entities().iter().map(|e| e.id()))
}
fn row(
    w: &World,
    id: Entity,
) -> Value {
    json!({"entity":handle(w,id),"name":w.get::<Name>(id).map(Name::as_str),
        "parent":w.get::<ChildOf>(id).map(|p|handle(w,p.parent())),
        "translation":w.get::<Transform>(id).map(|t|t.translation.to_array())})
}
pub fn value(v: &InspectorValue) -> Value {
    match v {
        InspectorValue::Float(x) => json!(x),
        InspectorValue::Int(x) => json!(x),
        InspectorValue::Bool(x) => json!(x),
        InspectorValue::Enum(x) | InspectorValue::ReadOnly(x) => json!(x),
        InspectorValue::Color(x) => json!(x),
        InspectorValue::Vec3(x) => json!(x),
    }
}
pub fn query(
    w: &World,
    req: &Value,
) -> Option<BrpResult> {
    let name = req.as_str().or_else(|| req["kind"].as_str())?;
    if !QUERIES.contains(&name) {
        return None;
    }
    Some(read(w, name, req))
}
fn read(
    w: &World,
    name: &str,
    req: &Value,
) -> BrpResult {
    let missing = || error(-32004, "capability unavailable in this fixture");
    let invalid = || error(-32602, "invalid query or stale handle");
    let skip = req["offset"].as_u64().unwrap_or(0) as usize;
    let limit = req["limit"].as_u64().unwrap_or(32) as usize;
    if !(1..=64).contains(&limit) {
        return Err(invalid());
    }
    let page = |mut items: Vec<Value>| {
        let more = items.len() > limit;
        items.truncate(limit);
        json!({"items":items,"next":more.then_some(skip+limit)})
    };
    Ok(match name {
        "entities"=>{
            let filter=req["name"].as_str().unwrap_or("");
            page(ids(w).filter(|id|filter.is_empty() || w.get::<Name>(*id).is_some_and(|s|s.as_str().contains(filter)))
                .skip(skip).take(limit+1).map(|id|row(w,id)).collect())
        }
        "entity"=>{
            let key=req["entity"].as_str().ok_or_else(invalid)?;
            let id=key.rsplit(':').next().and_then(|v|v.parse().ok()).and_then(Entity::try_from_bits).ok_or_else(invalid)?;
            if key!=handle(w,id){return Err(invalid())}
            let e=w.get_entity(id).map_err(|_|invalid())?;
            let mut item=row(w,id);
            item["components"]=json!(e.archetype().iter_components().filter_map(|c|w.components().get_info(c))
                .map(|c|c.name().to_string()).collect::<Vec<_>>());
            item["children"]=json!(e.get::<Children>().map(|c|c.iter().skip(skip).take(limit).map(|id|handle(w,id)).collect::<Vec<_>>()));
            if let Some(t)=e.get::<GlobalTransform>(){item["world_from_local"]=json!(t.to_matrix().to_cols_array())}
            item
        }
        "resources"=>page(w.iter_resources().skip(skip).take(limit+1).map(|(c,_)|json!(c.name().to_string())).collect()),
        "inspector"=>{
            let registry=w.get_resource::<InspectableRegistry>().ok_or_else(missing)?;
            let sections=registry.snapshot(w);
            let fields=sections.iter().filter(|s|req["section"].as_str().is_none_or(|key|key==s.id))
                .flat_map(|s|s.fields.iter().map(move|f|(&s.id,f)));
            page(fields.skip(skip).take(limit+1).map(|(section,f)|json!({
                "section":section,"field":f.id,"label":f.label,"kind":format!("{:?}",f.kind),"value":value(&f.value)
            })).collect())
        }
        "input"=>{
            let gate=w.get_resource::<UiInputGate>().ok_or_else(missing)?;
            let window=ids(w).find_map(|e|w.get::<Window>(e)).ok_or_else(missing)?;
            let selected=w.get_resource::<SelectedEntities>().map(|s|s.entities.iter().map(|id|handle(w,*id)).collect::<Vec<_>>());
            let owner=w.get_resource::<PointerCaptureState>().and_then(|s|s.owner.map(|id|id.0));
            json!({"over_ui":gate.pointer_over_ui,"dragging_ui":gate.pointer_dragging_ui,
                "keyboard_captured":gate.keyboard_captured,"capture":owner,"selected":selected,
                "focused":window.focused,"cursor_px":window.cursor_position().map(|v|v.to_array()),
                "physical_px":window.physical_cursor_position().map(|v|v.to_array()),"dpr":window.scale_factor(),
                "buttons":w.get_resource::<ButtonInput<MouseButton>>().map(|b|b.get_pressed().map(|v|format!("{v:?}")).collect::<Vec<_>>()),
                "keys":w.get_resource::<ButtonInput<KeyCode>>().map(|b|b.get_pressed().map(|v|format!("{v:?}")).collect::<Vec<_>>())})
        }
        "camera"|"project"|"ray"=>{
            let id=ids(w).find(|e|w.get::<Camera3d>(*e).is_some()).ok_or_else(missing)?;
            let cam=w.get::<Camera>(id).ok_or_else(missing)?;
            let tf=w.get::<GlobalTransform>(id).ok_or_else(missing)?;
            match name{
                "project"=>{
                    let pos:[f32;3]=serde_json::from_value(req["world"].clone()).map_err(|_|invalid())?;
                    json!({"logical_px":cam.world_to_viewport(tf,pos.into()).map_err(|_|invalid())?.to_array()})
                }
                "ray"=>{
                    let px:[f32;2]=serde_json::from_value(req["logical_px"].clone()).map_err(|_|invalid())?;
                    let ray=cam.viewport_to_world(tf,px.into()).map_err(|_|invalid())?;
                    json!({"origin":ray.origin.to_array(),"direction":ray.direction.to_array()})
                }
                _=>json!({"entity":handle(w,id),"logical_px":cam.logical_viewport_size().map(|v|v.to_array()),
                    "world_from_view":tf.to_matrix().to_cols_array(),"clip_from_view":cam.clip_from_view().to_cols_array()})
            }
        }
        "logs"=>page(w.get_resource::<LogRingBuffer>().ok_or_else(missing)?.snapshot().iter().rev().skip(skip).take(limit+1)
            .map(|e|json!({"level":format!("{:?}",e.level),"target":e.target,"message":e.message})).collect()),
        "metrics"=>{
            let m=w.get_resource::<FrameMetrics>().ok_or_else(missing)?;
            json!({"fps":m.fps,"frame_ms":m.frame_ms,"entities":m.entity_count,"svo_nodes":m.svo_node_count})
        }
        _=>return Err(invalid())
    })
}
