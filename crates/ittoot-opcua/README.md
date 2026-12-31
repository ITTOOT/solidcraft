# ittoot-opcua

The OPC UA link of the ITTOOT bridge: symbolic reads and writes of S7-1500 data blocks. Native only.

An S7-1500 keeps its optimised data blocks readable only by name, and OPC UA reads by name. A bridge key `Gantry_01_Live.driveX.cmd.start` becomes the node `ns=<siemens>;s="Gantry_01_Live"."driveX"."cmd"."start"`. The namespace is looked up by its URI on connect, not assumed.

## Public API

- `OpcUaConfig`: endpoint URL, optional user name and password, namespace URI, timeout and the folder for the client's certificates. `OpcUaConfig::new(endpoint_url, pki_dir)` uses the Siemens namespace and a 5 s timeout.
- `OpcUaDriver::new(OpcUaConfig)`: the link. It implements `ittoot_bridge::driver::PlcDriver`. The driver is synchronous, so the link owns a small tokio runtime and blocks on it. `write_many` writes several values in one request.
- `symbolic_node_name(key)` and `node_id_for(key, namespace)`: a bridge key as a Siemens node name and node id.
- `SIEMENS_NAMESPACE_URI`: the namespace Siemens publishes a PLC's data blocks under.

Errors are `ittoot_bridge::Error`.
